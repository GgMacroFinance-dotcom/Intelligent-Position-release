//! App 用的导出、导入接口（`docs/ip/desktop.md` 5.5）。包可能有几十 MB，所以走 HTTP，不走 `/ws`。
//!
//! 规则和 `/ws` 一样：同源、令牌、“管理”权限。导入只在桌面版（[`crate::App::with_pack_import`]）有；
//! 先 `POST /pack/preview` 传整个文件，内核留在内存里，人确认以后用回来的 `id` 调 `POST /pack/import`。

use std::future::Future;
use std::io::Cursor;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use ip_pack::{Finding, Opened};
use serde::{Deserialize, Serialize};

use super::{Choices, ExportOptions, Exported, Host, Report, export, import, listed_tools, preview};
use crate::App;

/// 导入前备份两个数据库和团队上下文，回备份放在哪。
pub type BackupFn = Box<dyn Fn() -> Pin<Box<dyn Future<Output = Result<String, String>> + Send>> + Send + Sync>;

/// 导入要用的东西，桌面版启动时给。
pub struct Importer {
    tcms: tcms_embed::Reviewer,
    /// 团队上下文仓库在哪，导出时读。
    context: PathBuf,
    backup: BackupFn,
    /// 预览过、等人确认的那一个包。只留最近一个。
    waiting: tokio::sync::Mutex<Option<(String, Arc<Opened>)>>,
    /// 导入过了，要重启才生效：在那以前不能改组织和路由，不然会用内存里旧的盖掉刚导入的。
    imported: AtomicBool,
}

impl Importer {
    pub(crate) fn require_restart(&self) {
        self.imported.store(true, Ordering::Release);
    }

    pub fn new(tcms: tcms_embed::Reviewer, context: PathBuf, backup: BackupFn) -> Self {
        Self {
            tcms,
            context,
            backup,
            waiting: tokio::sync::Mutex::default(),
            imported: AtomicBool::new(false),
        }
    }
}

/// 导入以后、重启以前，不能改组织和路由。
pub(crate) fn check_restarted(app: &App) -> Result<(), String> {
    match &app.pack {
        Some(p) if p.imported.load(Ordering::Acquire) => {
            Err("刚导入了 I.P. 包或修改了价格，要重新启动才生效，重启以后再改".into())
        }
        _ => Ok(()),
    }
}

pub(crate) fn routes(app: &App) -> Router {
    let mut router = Router::new().route("/pack/export", post(export_pack).get(describe_export));
    if app.pack.is_some() {
        router = router
            .route("/pack/preview", post(preview_pack))
            .layer(DefaultBodyLimit::max(ip_pack::MAX_TOTAL_BYTES as usize))
            .route("/pack/import", post(import_pack));
    }
    // 在读请求体以前就查权限：没有令牌的人不能让主机先收下 200 MB。
    router
        .layer(axum::middleware::from_fn_with_state(app.clone(), admin_only))
        .with_state(app.clone())
}

pub(crate) async fn admin_only(State(app): State<App>, request: Request, next: Next) -> Response {
    match crate::ws::admin_only(&app, request.headers()) {
        Ok(()) => next.run(request).await,
        Err(refused) => Failure::from(refused).into_response(),
    }
}

pub(crate) struct Failure(StatusCode, String);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

impl From<(StatusCode, String)> for Failure {
    fn from((status, error): (StatusCode, String)) -> Self {
        Self(status, error)
    }
}

pub(crate) fn bad(error: impl ToString) -> Failure {
    Failure(StatusCode::BAD_REQUEST, error.to_string())
}

fn conflict(error: impl ToString) -> Failure {
    Failure(StatusCode::CONFLICT, error.to_string())
}

pub(crate) fn internal(error: impl ToString) -> Failure {
    Failure(StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportBody {
    name: String,
    /// 查到像密钥的内容时抹掉再导出。
    #[serde(default)]
    redact: bool,
    /// 只有新版 ToB 客户端在看过快照后回传。旧客户端沿用原来的组织导出。
    context_snapshot: Option<String>,
}

#[derive(Serialize)]
struct Refused {
    error: &'static str,
    findings: Vec<Finding>,
}

/// 导出以前给人看的：包里会有什么。
#[derive(Serialize)]
struct Contents {
    /// 岗位的显示名。
    roles: Vec<String>,
    agents: usize,
    schedules: usize,
    /// 有记忆的岗位有几个。
    memories: usize,
    /// 团队上下文有几条。
    context: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    context_snapshot: Option<String>,
    /// 配置了团队上下文，但当前连接没有可用的完整导出来源。
    context_missing: bool,
    /// 哪里有像密钥的内容。不为空时要人改掉原文，或者明确同意抹掉。
    findings: Vec<Finding>,
    /// 用了、但不带走的东西。
    left_out: Vec<String>,
    notes: Vec<String>,
}

// admin_only 已检查来源和管理权限。无主机令牌时，匿名回环请求也能管理组织，
// 但不能借这个旧权限读取整个 TCMS 仓库。这里额外要求有效的管理设备令牌。
fn can_export_context(app: &App, headers: &HeaderMap) -> bool {
    app.pack.is_none()
        && app.export_context.is_some()
        && (app.requires_token()
            || headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                .and_then(|t| app.devices.authenticate(t))
                .is_some_and(|device| device.scope == crate::devices::Scope::Admin))
}

fn revision(pack: &ip_pack::Pack) -> &str {
    // 空仓库和没配仓库不同。空仓库产生第一次提交后也要重新确认。
    pack.manifest.context_commit.as_deref().unwrap_or("empty")
}

async fn describe_export(State(app): State<App>, headers: HeaderMap) -> Result<Json<Contents>, Failure> {
    let include = can_export_context(&app, &headers);
    let Exported { pack, findings, notes } = collect(&app, String::new(), include).await?;
    let context_missing = app.pack.is_none()
        && !include
        && (app.export_context.is_some()
            || app
                .org_admin
                .as_ref()
                .is_some_and(|a| !a.base.team_context.roles.is_empty()));
    let org = &pack.org;
    Ok(Json(Contents {
        roles: org
            .roles
            .iter()
            .map(|r| r.name.clone().unwrap_or_else(|| r.id.clone()))
            .collect(),
        agents: org.agents.len(),
        schedules: org.schedules.len(),
        memories: pack.memory.len(),
        context: super::count_entries(&pack.context),
        context_snapshot: include.then(|| revision(&pack).to_owned()),
        context_missing,
        findings,
        left_out: pack.manifest.left_out,
        notes,
    }))
}

/// 回包的内容；查到像密钥的内容、又没说要抹掉时回 422 和在哪。
async fn export_pack(
    State(app): State<App>,
    headers: HeaderMap,
    Json(body): Json<ExportBody>,
) -> Result<Response, Failure> {
    let include = body.context_snapshot.is_some();
    if include && !can_export_context(&app, &headers) {
        return Err(conflict("当前连接不能导出团队上下文，请核对主机配置和管理设备权限"));
    }
    let exported = collect(&app, body.name, include).await?;
    if let Some(expected) = body.context_snapshot
        && expected != revision(&exported.pack)
    {
        return Err(conflict("团队上下文已更新，请重新打开导出窗口核对内容"));
    }
    if !exported.findings.is_empty() && !body.redact {
        let refused = Refused {
            error: "查到像密钥的内容，没有导出",
            findings: exported.findings,
        };
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, Json(refused)).into_response());
    }
    let bytes = tokio::task::spawn_blocking(move || exported.pack.write(Cursor::new(Vec::new())))
        .await
        .map_err(internal)?
        .map_err(internal)?
        .into_inner();
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((headers, bytes).into_response())
}

async fn collect(app: &App, name: String, include: bool) -> Result<Exported, Failure> {
    let admin = app
        .org_admin
        .as_ref()
        .ok_or_else(|| conflict("这台主机不是按配置启动的，不能导出"))?;
    let context = if include {
        app.export_context.as_deref()
    } else {
        app.pack.as_ref().map(|p| p.context.as_path())
    };
    export(
        &admin.base,
        app.runtime.store(),
        ExportOptions {
            name,
            context,
            listed_tools: app
                .mcp
                .as_ref()
                .map(|hub| listed_tools(hub, &admin.base))
                .unwrap_or_default(),
            app_servers: app.tools.as_ref().map(|t| t.app().clone()).unwrap_or_default(),
            ..ExportOptions::default()
        },
    )
    .await
    .map_err(|e| {
        if include {
            // 仓库位置只属于主机，错误链可能含有绝对路径。
            tracing::warn!(error = %e, "完整导出失败");
            conflict("完整导出失败，请管理员检查团队上下文仓库和组织配置")
        } else {
            internal(format!("{e:#}"))
        }
    })
}

#[derive(Serialize)]
struct Previewed {
    id: String,
    report: Report,
}

/// 请求体是整个 `.ipctx` 文件。只检查和比较，什么都不写。
async fn preview_pack(State(app): State<App>, body: Bytes) -> Result<Json<Previewed>, Failure> {
    let importer = app.pack.as_ref().ok_or_else(no_import)?;
    // 解压和算校验和要一点时间，不占着跑员工的线程。
    let opened = tokio::task::spawn_blocking(move || ip_pack::read(Cursor::new(body)))
        .await
        .map_err(internal)?
        .map_err(bad)?;
    let report = preview(&host(&app, importer)?, &opened, &Choices::default())
        .await
        .map_err(conflict)?;
    let id = uuid::Uuid::new_v4().to_string();
    *importer.waiting.lock().await = Some((id.clone(), Arc::new(opened)));
    Ok(Json(Previewed { id, report }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportBody {
    /// 预览时回的。
    id: String,
    #[serde(default)]
    choices: Choices,
}

#[derive(Serialize)]
struct Imported {
    report: Report,
    /// 导入前的备份在哪。
    backup: String,
}

/// 写入。成功以后要重启内核才生效。
async fn import_pack(State(app): State<App>, Json(body): Json<ImportBody>) -> Result<Json<Imported>, Failure> {
    // App 的连接断了也要做完：放到自己的任务里，不跟着请求一起取消。
    tokio::spawn(async move { run_import(&app, body).await })
        .await
        .map_err(internal)?
        .map(Json)
}

async fn run_import(app: &App, body: ImportBody) -> Result<Imported, Failure> {
    let importer = app.pack.as_ref().ok_or_else(no_import)?;
    let admin = app.org_admin.as_ref().ok_or_else(no_import)?;
    // 这一把锁拦住同时点两次导入，也让预览和导入不交错。
    let mut waiting = importer.waiting.lock().await;
    let opened = match waiting.as_ref() {
        Some((id, opened)) if *id == body.id => opened.clone(),
        _ => return Err(conflict("这次预览已经过期了，重新选一次文件")),
    };
    // 和在线改组织、改路由规则互斥，次序和 `org_admin::change` 一样。
    let _overlay = admin.overlay.lock().await;
    let _rules = app.rules_lock.lock().await;
    check_restarted(app).map_err(conflict)?;
    let busy = app.runtime.busy_agents();
    if !busy.is_empty() {
        let names: Vec<&str> = busy.iter().map(|a| a.as_str()).collect();
        return Err(conflict(format!(
            "员工 {} 还在干活，等他们做完或停下再导入",
            names.join("、")
        )));
    }
    let backup = (importer.backup)()
        .await
        .map_err(|e| internal(format!("导入前备份失败，什么都没改：{e}")))?;
    let report = import(&host(app, importer)?, &opened, &body.choices)
        .await
        .map_err(conflict)?;
    importer.require_restart();
    *waiting = None;
    Ok(Imported { report, backup })
}

fn no_import() -> Failure {
    conflict("只有桌面版能导入 I.P. 包")
}

fn host<'a>(app: &'a App, importer: &'a Importer) -> Result<Host<'a>, Failure> {
    let admin = app.org_admin.as_ref().ok_or_else(no_import)?;
    Ok(Host {
        base: &admin.base,
        store: app.runtime.store(),
        tcms: Some(&importer.tcms),
        servers: app.tools.as_ref().ok_or_else(no_import)?.all(),
    })
}
