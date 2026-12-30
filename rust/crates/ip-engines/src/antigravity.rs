//! Google Antigravity 引擎（`docs/ip/m2-spec.md` D-65）：经 Agent Client Protocol 调官方原版 `agy acp`。
//!
//! 按 Antigravity 附加条款第 6 条：允许“经支持的接口运行未修改的 Antigravity harness”，包括用第三方界面
//! 经 ACP 包装它、从别的 harness 把它当工具或子智能体调；不允许把 Antigravity 的凭据（如 OAuth 令牌）
//! 直接用在官方运行时之外、改动或绕过运行时、把它当成裸的模型代理、在多人之间共用或转售额度。
//! 所以这里只做 ACP 客户端：`agy` 用它自己的智能体循环和工具干活，ip 只交任务、看过程、按规则答复权限请求；
//! 凭据由 `agy` 自己存（部署主人在主机上经 `ip subscription login antigravity` 登录），ip 不读。
//!
//! 每轮起一个 `agy acp` 进程：`initialize` → `session/new`（或续接已有会话）→ `session/prompt`，
//! 拿到 `stopReason` 后结束进程。组织工具以 HTTP MCP 服务器的形式在 `session/new` 里交给它，
//! 令牌放在请求头里、经标准输入传，不进命令行参数。
//!
//! 命令审批已用 agy 1.6.6 实测，见 docs/ip/acceptance-2026-12-30-engine-approvals.md。

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ip_core::Body;
use ip_models::Usage;
use ip_runtime::engine::{BoxFuture, Engine, McpGrant, TurnContext, TurnReport};
use ip_tools::EngineJail;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::acp::{self, AgentCaps, Client, Conn, RpcError};
use crate::process::{self, GroupGuard, clip};
use crate::subscription::{self as sub, Auth, AuthMode, CliKind};

const NAME: &str = "Antigravity";
/// MCP 服务端在 `agy` 里的名字。
const MCP_NAME: &str = "ip";

/// `agy` 能动工作目录的程度，按权限请求里工具调用的种类（ACP 的 `ToolKind`）答复。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AntigravityAccess {
    /// 只放行读、搜索、思考。
    ReadOnly,
    /// 再放行改、删、移动工作目录里的文件和执行命令（命令在 `agy --sandbox` 的终端沙箱里跑）。
    #[default]
    WorkspaceWrite,
}

/// `engines.<岗位>`，`kind: antigravity`。
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntigravityConfig {
    /// 可执行文件，默认 `agy`（在 PATH 里找）。
    #[serde(default = "default_command")]
    pub command: String,
    /// 第一版只支持部署主人的订阅，要写 `auth: subscription`。
    #[serde(default)]
    pub auth: AuthMode,
    #[serde(default)]
    pub access: AntigravityAccess,
    /// 是否放行联网抓取（ACP 的 `fetch` 类工具调用）。
    #[serde(default)]
    pub network: bool,
    /// 一轮最长多久，到时整组终止进程。
    #[serde(default = "default_timeout")]
    pub turn_timeout_secs: u64,
    /// 这个岗位同时最多跑几个 `agy` 进程。省略是 1，最多 2。
    #[serde(default)]
    pub max_concurrency: Option<usize>,
}

fn default_command() -> String {
    "agy".into()
}

fn default_timeout() -> u64 {
    1800
}

impl AntigravityConfig {
    pub fn concurrency(&self) -> usize {
        sub::concurrency(self.auth, self.max_concurrency)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.auth != AuthMode::Subscription {
            return Err("Antigravity 引擎第一版只支持部署主人的订阅，要写 auth: subscription".into());
        }
        sub::validate(self.auth, None, self.max_concurrency, false)
    }
}

pub struct AntigravityEngine {
    config: AntigravityConfig,
    auth: Auth,
    /// 每个员工的临时文件放在 `<home_root>/<员工 id>`；`HOME` 用订阅目录（`agy` 的设置和会话记录在它下面的 `.gemini`）。
    home_root: PathBuf,
    /// 引擎进程的外层沙箱（D-73）。
    jail: EngineJail,
    slots: Semaphore,
}

impl AntigravityEngine {
    pub fn new(config: AntigravityConfig, auth: Auth, home_root: impl Into<PathBuf>) -> Arc<Self> {
        Self::jailed(config, auth, home_root, EngineJail::None)
    }

    /// 同 [`Self::new`]，引擎进程包在 `jail` 里（D-73）。
    pub fn jailed(config: AntigravityConfig, auth: Auth, home_root: impl Into<PathBuf>, jail: EngineJail) -> Arc<Self> {
        let slots = Semaphore::new(config.concurrency());
        Arc::new(Self {
            config,
            auth,
            home_root: home_root.into(),
            jail,
            slots,
        })
    }

    /// `agy acp` 的参数。命令在终端沙箱里跑；有组织工具时每个会话一个进程（官方文档：编辑器配的 HTTP MCP 服务器要这样）。
    fn args(&self, mcp: bool) -> Vec<String> {
        let mut a: Vec<String> = ["acp", "--sandbox", "--disable-telemetry"].map(String::from).into();
        if mcp {
            a.push("--process-per-session".into());
        }
        a
    }

    async fn run(&self, ctx: TurnContext<'_>) -> TurnReport {
        let started = Instant::now();
        let timeout = self.turn_timeout();
        let fail = |e: String| TurnReport {
            error: Some(sub::hint(CliKind::Antigravity, e)),
            session_usage: Some(ctx.session_usage),
            ..TurnReport::default()
        };
        let _slot = match process::acquire(&self.slots, timeout, NAME).await {
            Ok(slot) => slot,
            Err(e) => return fail(e),
        };
        let Some(workspace) = ctx.workspace else {
            return fail("Antigravity 引擎需要工作目录：这个员工的 tools 不能设为 false".into());
        };
        let Auth::Subscription(subscription) = &self.auth else {
            return fail("Antigravity 引擎只支持部署主人的订阅".into());
        };
        let workspace = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
        let scratch = self.home_root.join(ctx.agent.id.as_str());
        if let Err(e) = std::fs::create_dir_all(&scratch) {
            return fail(format!("创建 {} 失败：{e}", scratch.display()));
        }

        let mut cmd = process::command(
            &self.jail,
            &self.config.command,
            &workspace,
            &[&subscription.dir, &scratch],
        );
        cmd.args(self.args(ctx.mcp.is_some()))
            .env("HOME", &subscription.dir)
            .env("TMPDIR", &scratch);
        // 凭据在系统钥匙串里（官方文档：Linux 上是 Secret Service/dbus），要带上会话总线的地址才找得到。
        for var in ["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "LANG"] {
            if let Some(v) = std::env::var_os(var) {
                cmd.env(var, v);
            }
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return fail(format!("启动 {} 失败：{e}", self.config.command)),
        };
        let _group = GroupGuard(child.id().and_then(|p| i32::try_from(p).ok()));
        let stderr = child.stderr.take().map(|s| tokio::spawn(process::tail(s)));
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return fail("拿不到 agy 的标准输入输出".into());
        };
        let mut conn = Conn::new(stdin, stdout);
        let mut turn = Turn::new(&ctx, &workspace, self.config.access, self.config.network);

        let outcome = tokio::time::timeout(
            timeout.saturating_sub(started.elapsed()),
            converse(&mut conn, &mut turn, &ctx, &workspace),
        )
        .await;
        turn.flush().await;
        let mut report = TurnReport {
            steps: turn.steps,
            usage: Usage::default(),
            cost_usd: 0.0,
            session_usage: Some(ctx.session_usage),
            session_id: turn.session.clone(),
            error: None,
        };
        report.error = match outcome {
            Err(_) => Some(format!("{NAME} 超过 {} 秒没有完成，已终止", timeout.as_secs())),
            Ok(Ok(())) => None,
            Ok(Err(e)) => {
                drop(conn);
                let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
                let tail = match stderr {
                    Some(task) => tokio::time::timeout(Duration::from_secs(2), task)
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .unwrap_or_default(),
                    None => String::new(),
                };
                let hint = tail
                    .lines()
                    .rev()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .filter(|l| !e.contains(l))
                    .map(|l| format!("（{l}）"))
                    .unwrap_or_default();
                Some(sub::hint(CliKind::Antigravity, format!("{NAME} 报错：{e}{hint}")))
            }
        };
        report
    }
}

/// 一轮的对话：初始化、开或续会话、交任务，等到 `stopReason`。
async fn converse(conn: &mut Conn, turn: &mut Turn<'_>, ctx: &TurnContext<'_>, workspace: &Path) -> Result<(), String> {
    let init = conn
        .call("initialize", acp::initialize_params(), turn)
        .await
        .map_err(|e| format!("初始化失败：{e}"))?;
    let caps = AgentCaps::from_initialize(&init)?;
    let mcp_servers = match &ctx.mcp {
        Some(grant) if caps.mcp_http => vec![mcp_server(grant)],
        Some(_) => {
            turn.warnings
                .push("这个版本的 agy 不支持 HTTP MCP 服务器，员工用不了组织工具".into());
            vec![]
        }
        None => vec![],
    };
    let cwd = workspace.display().to_string();
    let (session, first) = match ctx.session {
        Some(id) if caps.resume => {
            let params = json!({"sessionId": id, "cwd": cwd, "mcpServers": mcp_servers});
            conn.call("session/resume", params, turn).await.map_err(session_error)?;
            (id.to_string(), false)
        }
        Some(id) if caps.load_session => {
            // `session/load` 会把整段历史重放成 `session/update`，回复之前的都不记。
            turn.replaying = true;
            let params = json!({"sessionId": id, "cwd": cwd, "mcpServers": mcp_servers});
            let loaded = conn.call("session/load", params, turn).await;
            turn.replaying = false;
            loaded.map_err(session_error)?;
            (id.to_string(), false)
        }
        Some(_) => return Err("这个版本的 agy 不支持续接会话（没有 loadSession 或 resume）".into()),
        None => {
            let created = conn
                .call("session/new", json!({"cwd": cwd, "mcpServers": mcp_servers}), turn)
                .await
                .map_err(session_error)?;
            let id = created
                .get("sessionId")
                .and_then(Value::as_str)
                .ok_or("session/new 没有回 sessionId")?
                .to_string();
            (id, true)
        }
    };
    turn.session = Some(session.clone());
    let text = if first {
        format!("{}\n\n---\n\n{}", ctx.system_prompt, ctx.input)
    } else {
        ctx.input.to_string()
    };
    let result = conn
        .call(
            "session/prompt",
            json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
            turn,
        )
        .await
        .map_err(|e| e.to_string())?;
    match result.get("stopReason").and_then(Value::as_str) {
        Some("end_turn") => Ok(()),
        Some("max_tokens") => Err("回复超过了模型的输出上限（max_tokens）".into()),
        Some("max_turn_requests") => Err("这一轮的模型调用次数到了上限（max_turn_requests）".into()),
        Some("refusal") => Err("模型拒绝了这个请求（refusal）".into()),
        Some("cancelled") => Err("这一轮被取消了（cancelled）".into()),
        other => Err(format!(
            "没有报告这一轮怎么结束（stopReason：{}）{}",
            other.unwrap_or("没给"),
            turn.warnings.last().map(|w| format!("；{w}")).unwrap_or_default()
        )),
    }
}

/// 开会话失败：`Authentication required` 说成没登录。
fn session_error(e: RpcError) -> String {
    match e {
        RpcError::Remote { code, .. } if code == acp::AUTH_REQUIRED => {
            "没登录或登录已过期（Authentication required）".into()
        }
        other => format!("开会话失败：{other}"),
    }
}

/// 组织工具：HTTP MCP 服务器，令牌在请求头里。
fn mcp_server(grant: &McpGrant) -> Value {
    json!({
        "type": "http",
        "name": MCP_NAME,
        "url": grant.url,
        "headers": [{"name": "Authorization", "value": format!("Bearer {}", grant.token)}],
    })
}

/// 一轮里的状态：把 `session/update` 写进对话，按规则答复权限请求。
struct Turn<'a> {
    ctx: &'a TurnContext<'a>,
    workspace: PathBuf,
    access: AntigravityAccess,
    network: bool,
    session: Option<String>,
    /// `session/load` 重放历史时为真，这时的更新不记。
    replaying: bool,
    /// 还没写进对话的回复文字（ACP 按片段发）。
    text: String,
    steps: u32,
    /// 工具调用 id → 种类、涉及的路径、参数，权限请求里常常只带 id。
    calls: std::collections::HashMap<String, Call>,
    /// 已经写过结果的工具调用。
    finished: std::collections::HashSet<String>,
    warnings: Vec<String>,
}

impl<'a> Turn<'a> {
    fn new(ctx: &'a TurnContext<'a>, workspace: &Path, access: AntigravityAccess, network: bool) -> Self {
        Self {
            ctx,
            workspace: workspace.to_path_buf(),
            access,
            network,
            session: None,
            replaying: false,
            text: String::new(),
            steps: 0,
            calls: Default::default(),
            finished: Default::default(),
            warnings: vec![],
        }
    }

    async fn append(&mut self, body: Body) {
        if !matches!(body, Body::ToolResult { .. }) {
            self.steps += 1;
        }
        if let Err(e) = self.ctx.sink.append(body).await {
            tracing::warn!(engine = NAME, error = %e, "写回引擎的输出失败");
        }
    }

    /// 攒着的回复文字写成一条消息。
    async fn flush(&mut self) {
        let text = std::mem::take(&mut self.text);
        if !text.trim().is_empty() {
            self.append(Body::text(text)).await;
        }
    }

    fn remember(&mut self, call: &Value) {
        let Some(id) = call.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        let entry = self.calls.entry(id.to_string()).or_default();
        if let Some(kind) = call.get("kind").and_then(Value::as_str) {
            entry.kind = kind.to_string();
        }
        if let Some(locations) = call.get("locations").and_then(Value::as_array) {
            entry.paths = locations
                .iter()
                .filter_map(|l| l.get("path").and_then(Value::as_str))
                .map(String::from)
                .collect();
        }
        if let Some(title) = call.get("title").and_then(Value::as_str) {
            entry.title = title.to_string();
        }
        if let Some(input) = call.get("rawInput").filter(|v| !v.is_null()) {
            entry.input = input.clone();
        }
    }

    async fn update(&mut self, update: &Value) {
        let kind = update.get("sessionUpdate").and_then(Value::as_str).unwrap_or_default();
        match kind {
            "agent_message_chunk" => {
                self.text
                    .push_str(&acp::content_text(update.get("content").unwrap_or(&Value::Null)));
            }
            "tool_call" => {
                self.flush().await;
                self.remember(update);
                let id = str_of(update, "toolCallId").to_string();
                let tool_kind = update.get("kind").and_then(Value::as_str).unwrap_or("other");
                self.append(Body::ToolCall {
                    call_id: id.clone(),
                    name: format!("antigravity.{tool_kind}"),
                    input: json!({
                        "title": str_of(update, "title"),
                        "input": update.get("rawInput").cloned().unwrap_or(Value::Null),
                    }),
                })
                .await;
                self.finish_call(&id, update).await;
            }
            "tool_call_update" => {
                self.remember(update);
                let id = str_of(update, "toolCallId").to_string();
                self.finish_call(&id, update).await;
            }
            // 思考、计划、用量、可用命令、模式变化不记。
            _ => tracing::debug!(update = kind, "忽略 Antigravity 的 session/update"),
        }
    }

    /// 状态到了 completed / failed 时写一条工具结果（每个调用只写一次）。
    async fn finish_call(&mut self, id: &str, update: &Value) {
        let status = update.get("status").and_then(Value::as_str).unwrap_or_default();
        if !matches!(status, "completed" | "failed") || id.is_empty() || !self.finished.insert(id.to_string()) {
            return;
        }
        let mut output = acp::content_text(update.get("content").unwrap_or(&Value::Null));
        if output.is_empty()
            && let Some(raw) = update.get("rawOutput").filter(|v| !v.is_null())
        {
            output = raw.as_str().map_or_else(|| raw.to_string(), String::from);
        }
        self.append(Body::ToolResult {
            call_id: id.to_string(),
            ok: status == "completed",
            output: clip(&output),
        })
        .await;
    }
}

fn str_of<'v>(v: &'v Value, key: &str) -> &'v str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// 记下的一次工具调用。
#[derive(Clone, Debug)]
struct Call {
    /// ACP 的 `ToolKind`：`read`、`edit`、`execute`、`fetch` 等。
    kind: String,
    /// 涉及的路径（`locations`）。
    paths: Vec<String>,
    title: String,
    /// `rawInput`，没给时是 `null`。
    input: Value,
}

impl Default for Call {
    fn default() -> Self {
        Self {
            kind: "other".into(),
            paths: vec![],
            title: String::new(),
            input: Value::Null,
        }
    }
}

/// 比对 `action_approvals` 规则用的参数：`rawInput` 原样；它没有 `command`、`path` 这类主要参数时，
/// 补上第一个涉及的路径（工作目录里的写成相对路径，好写 `antigravity.edit(deploy/*)`），再补上标题。
fn rule_args(call: &Call, workspace: &Path) -> Value {
    let mut args = match &call.input {
        Value::Object(o) => o.clone(),
        Value::Null => serde_json::Map::new(),
        other => {
            let mut m = serde_json::Map::new();
            m.insert("input".into(), other.clone());
            m
        }
    };
    // agy 1.6.6 把终端命令放在 rawInput.CommandLine。只在 ACP 的执行请求中补齐
    // 审批规则和卡片用的 command，避免按整个 JSON（或路径）匹配而漏掉命令前缀。
    if call.kind == "execute"
        && !["command", "cmd"]
            .iter()
            .any(|k| args.get(*k).is_some_and(|v| !v.is_null()))
        && let Some(Value::String(command)) = args.get("CommandLine")
    {
        args.insert("command".into(), Value::String(command.clone()));
    }
    let has_main = ["command", "cmd", "path", "file_path", "url"]
        .iter()
        .any(|k| args.get(*k).is_some_and(|v| !v.is_null()));
    if !has_main && let Some(path) = call.paths.first() {
        let p = Path::new(path);
        let shown = p
            .strip_prefix(workspace)
            .map_or_else(|_| path.clone(), |r| r.display().to_string());
        args.insert("path".into(), Value::String(shown));
    }
    if !call.title.is_empty() {
        args.entry("title").or_insert_with(|| Value::String(call.title.clone()));
    }
    Value::Object(args)
}

impl Client for Turn<'_> {
    fn on_request<'b>(&'b mut self, method: &'b str, params: &'b Value) -> BoxFuture<'b, Result<Value, RpcError>> {
        Box::pin(async move {
            if method != "session/request_permission" {
                // 没声明文件、终端能力，智能体不该来要；来了一律说没有这个方法。
                return Err(RpcError::Remote {
                    code: acp::METHOD_NOT_FOUND,
                    message: format!("intelligent-position 不提供 {method}"),
                });
            }
            let call = params.get("toolCall").cloned().unwrap_or(Value::Null);
            self.remember(&call);
            let id = str_of(&call, "toolCallId");
            let info = self.calls.get(id).cloned().unwrap_or_default();
            let mut allow = allowed(&info.kind, &info.paths, self.access, self.network, &self.workspace);
            if !allow {
                self.warnings
                    .push(format!("拒绝了 {} 类的操作（{}）", info.kind, info.title));
            } else if let Some(gate) = self.ctx.actions {
                // 先过上面的权限规则，再看要不要问人：问人只会多一道关，不会放行本来拒绝的（D-67，backlog E-20）。
                let tool = format!("antigravity.{}", info.kind);
                let args = rule_args(&info, &self.workspace);
                if gate.needs(&tool, &args) {
                    // 先把攒着的回复写进对话，人点开卡片时能看到员工为什么要做这件事。
                    self.flush().await;
                    if let Err(reason) = gate.ask(&tool, &args).await {
                        allow = false;
                        self.warnings.push(reason);
                    }
                }
            }
            Ok(json!({"outcome": pick_option(params.get("options"), allow)}))
        })
    }

    fn on_notification<'b>(&'b mut self, method: &'b str, params: &'b Value) -> BoxFuture<'b, ()> {
        Box::pin(async move {
            if method == "session/update"
                && !self.replaying
                && let Some(update) = params.get("update")
            {
                self.update(update).await;
            }
        })
    }
}

/// 权限规则：涉及的路径都要在工作目录里；读、搜索、思考总是放行；改、删、移动、执行要 `workspace-write`，
/// 改、删、移动还必须说明动哪些路径；联网抓取要 `network: true`；别的（切模式、其他）一律拒绝。
fn allowed(kind: &str, paths: &[String], access: AntigravityAccess, network: bool, workspace: &Path) -> bool {
    if !paths.iter().all(|p| inside(workspace, p)) {
        return false;
    }
    let write = access == AntigravityAccess::WorkspaceWrite;
    match kind {
        "read" | "search" | "think" => true,
        "edit" | "delete" | "move" => write && !paths.is_empty(),
        "execute" => write,
        "fetch" => network,
        _ => false,
    }
}

/// `path`（相对的按工作目录算）去掉 `.`、`..` 以后是否在工作目录里；已存在的路径按真实路径算，挡住符号链接。
fn inside(workspace: &Path, path: &str) -> bool {
    let joined = workspace.join(path);
    let mut normal = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::ParentDir => {
                if !normal.pop() {
                    return false;
                }
            }
            Component::CurDir => {}
            other => normal.push(other),
        }
    }
    let real = std::fs::canonicalize(&normal).unwrap_or(normal);
    real.starts_with(workspace)
}

/// 从权限请求的选项里挑一个：放行挑 `allow_once`，拒绝挑 `reject_once`（没有就挑 `reject_always`）。
/// 都没有时回 `cancelled`。
fn pick_option(options: Option<&Value>, allow: bool) -> Value {
    let wanted: &[&str] = if allow {
        &["allow_once"]
    } else {
        &["reject_once", "reject_always"]
    };
    let options = options.and_then(Value::as_array).cloned().unwrap_or_default();
    wanted
        .iter()
        .find_map(|k| {
            options
                .iter()
                .find(|o| o.get("kind").and_then(Value::as_str) == Some(*k))
                .and_then(|o| o.get("optionId").cloned())
        })
        .map_or_else(
            || json!({"outcome": "cancelled"}),
            |id| json!({"outcome": "selected", "optionId": id}),
        )
}

impl Engine for AntigravityEngine {
    fn kind(&self) -> &str {
        "antigravity"
    }

    fn turn_timeout(&self) -> Duration {
        Duration::from_secs(self.config.turn_timeout_secs.max(1))
    }

    fn turn<'a>(&'a self, ctx: TurnContext<'a>) -> BoxFuture<'a, TurnReport> {
        Box::pin(self.run(ctx))
    }

    fn session_kind(&self) -> &str {
        "antigravity:subscription"
    }

    fn owners(&self) -> Option<&[String]> {
        match &self.auth {
            Auth::Subscription(s) => Some(&s.owners),
            // 不会出现（配置校验只放行订阅）；万一出现也按最严的来：没有外部渠道的人能用。
            Auth::ApiKey(_) => Some(&[]),
        }
    }
}

/// 查订阅目录里有没有登录（`ip subscription status antigravity`、`ip check` 用）：起 `agy acp`，
/// `initialize` 后在临时目录里开一个会话，回 `Authentication required` 就是没登录。不调模型。
pub async fn probe_login(program: &str, dir: &Path) -> Result<(), String> {
    struct Quiet;
    impl Client for Quiet {
        fn on_request<'a>(&'a mut self, method: &'a str, _: &'a Value) -> BoxFuture<'a, Result<Value, RpcError>> {
            Box::pin(async move {
                Err(RpcError::Remote {
                    code: acp::METHOD_NOT_FOUND,
                    message: format!("intelligent-position 不提供 {method}"),
                })
            })
        }
        fn on_notification<'a>(&'a mut self, _: &'a str, _: &'a Value) -> BoxFuture<'a, ()> {
            Box::pin(async {})
        }
    }
    let cwd = std::env::temp_dir().join(format!("ip-agy-probe-{}", std::process::id()));
    std::fs::create_dir_all(&cwd).map_err(|e| format!("创建 {} 失败：{e}", cwd.display()))?;
    // 主人登录用的探测，不包外层沙箱。
    let mut cmd = process::command(&EngineJail::None, program, &cwd, &[]);
    cmd.args(["acp", "--disable-telemetry"]).env("HOME", dir);
    for var in ["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "LANG"] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("启动 {program} 失败：{e}"))?;
    let _group = GroupGuard(child.id().and_then(|p| i32::try_from(p).ok()));
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("拿不到 agy 的标准输入输出".into());
    };
    let mut conn = Conn::new(stdin, stdout);
    let check = async {
        let init = conn
            .call("initialize", acp::initialize_params(), &mut Quiet)
            .await
            .map_err(|e| format!("初始化失败：{e}"))?;
        AgentCaps::from_initialize(&init)?;
        conn.call(
            "session/new",
            json!({"cwd": cwd.display().to_string(), "mcpServers": []}),
            &mut Quiet,
        )
        .await
        .map(|_| ())
        .map_err(session_error)
    };
    let result = tokio::time::timeout(Duration::from_secs(30), check)
        .await
        .unwrap_or_else(|_| Err("30 秒没有回复".into()));
    let _ = std::fs::remove_dir_all(&cwd);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_only_takes_subscription() {
        let c: AntigravityConfig = serde_json::from_str(r#"{"auth": "subscription"}"#).unwrap();
        assert_eq!(c.command, "agy");
        assert_eq!(c.access, AntigravityAccess::WorkspaceWrite);
        assert_eq!((c.turn_timeout_secs, c.concurrency(), c.network), (1800, 1, false));
        assert!(c.validate().is_ok());
        let keyed: AntigravityConfig = serde_json::from_str("{}").unwrap();
        assert!(keyed.validate().is_err(), "没写 auth: subscription");
        for bad in [
            r#"{"api_key_env": "K"}"#,
            r#"{"price": {"input": 1, "output": 1}}"#,
            r#"{"model": "x"}"#,
        ] {
            assert!(serde_json::from_str::<AntigravityConfig>(bad).is_err(), "{bad}");
        }
        let many: AntigravityConfig =
            serde_json::from_str(r#"{"auth": "subscription", "max_concurrency": 3}"#).unwrap();
        assert!(many.validate().is_err());
    }

    #[test]
    fn args_and_mcp_server() {
        let e = AntigravityEngine::new(
            serde_json::from_str(r#"{"auth": "subscription"}"#).unwrap(),
            Auth::Subscription(sub::Subscription {
                dir: "/d".into(),
                owners: vec![],
            }),
            "/tmp/ip-engines",
        );
        assert_eq!(e.args(false).join(" "), "acp --sandbox --disable-telemetry");
        assert_eq!(
            e.args(true).join(" "),
            "acp --sandbox --disable-telemetry --process-per-session"
        );
        assert_eq!(
            (e.kind(), e.session_kind()),
            ("antigravity", "antigravity:subscription")
        );
        let server = mcp_server(&McpGrant {
            url: "http://127.0.0.1:7878/mcp".into(),
            token: "ipt_x".into(),
        });
        assert_eq!(server["type"], "http");
        assert_eq!(server["headers"][0]["value"], "Bearer ipt_x");
    }

    #[test]
    fn permission_rules() {
        let ws = std::env::temp_dir();
        let ws = std::fs::canonicalize(&ws).unwrap();
        let inside_ws = ws.join("a.rs").display().to_string();
        let w = AntigravityAccess::WorkspaceWrite;
        let r = AntigravityAccess::ReadOnly;
        assert!(allowed("read", std::slice::from_ref(&inside_ws), r, false, &ws));
        assert!(allowed("read", &[], r, false, &ws));
        assert!(!allowed("read", &["/etc/passwd".into()], w, false, &ws), "工作目录外");
        assert!(
            !allowed("read", &["../../etc/passwd".into()], w, false, &ws),
            "用 .. 跳出去"
        );
        assert!(allowed("edit", &["src/a.rs".into()], w, false, &ws));
        assert!(!allowed("edit", &["src/a.rs".into()], r, false, &ws), "只读");
        assert!(!allowed("edit", &[], w, false, &ws), "改文件要说明路径");
        assert!(allowed("execute", &[], w, false, &ws));
        assert!(!allowed("execute", &[], r, false, &ws));
        assert!(!allowed("fetch", &[], w, false, &ws));
        assert!(allowed("fetch", &[], w, true, &ws));
        assert!(!allowed("switch_mode", &[], w, true, &ws));
        assert!(!allowed("other", &[], w, true, &ws));
    }

    #[test]
    fn execute_uses_antigravity_command_line_before_path() {
        let ws = Path::new("/w");
        let mut call = Call {
            kind: "execute".into(),
            input: json!({"CommandLine": "git push origin main", "WaitMsBeforeAsync": 500, "path": "repo"}),
            title: "运行命令".into(),
            ..Call::default()
        };
        let args = rule_args(&call, ws);
        assert_eq!(args["command"], "git push origin main");
        assert_eq!(args["CommandLine"], args["command"]);
        assert!(call.input.get("command").is_none());

        call.input["cmd"] = json!("ls");
        assert!(rule_args(&call, ws).get("command").is_none());
        call.input["command"] = json!("git status");
        assert_eq!(rule_args(&call, ws)["command"], "git status");

        call.kind = "edit".into();
        call.input = json!({"CommandLine": "example", "path": "a.txt"});
        let args = rule_args(&call, ws);
        assert!(args.get("command").is_none());
        assert_eq!(args["path"], "a.txt");
        assert_eq!(args["title"], "运行命令");
    }

    #[test]
    fn rule_args_fill_in_a_relative_path() {
        let ws = Path::new("/w");
        let exec = Call {
            kind: "execute".into(),
            input: json!({"command": "git push"}),
            title: "运行 git push".into(),
            ..Call::default()
        };
        assert_eq!(rule_args(&exec, ws)["command"], "git push", "rawInput 原样");
        let edit = Call {
            kind: "edit".into(),
            paths: vec!["/w/deploy/a.yaml".into()],
            ..Call::default()
        };
        assert_eq!(
            rule_args(&edit, ws),
            json!({"path": "deploy/a.yaml"}),
            "工作目录里的写成相对路径"
        );
        let outside = Call {
            paths: vec!["/etc/hosts".into()],
            input: json!({"note": 1}),
            ..Call::default()
        };
        assert_eq!(rule_args(&outside, ws)["path"], "/etc/hosts");
    }

    #[test]
    fn picks_permission_options() {
        let options = json!([
            {"optionId": "a1", "name": "允许一次", "kind": "allow_once"},
            {"optionId": "a2", "name": "总是允许", "kind": "allow_always"},
            {"optionId": "r1", "name": "拒绝", "kind": "reject_once"},
        ]);
        assert_eq!(
            pick_option(Some(&options), true),
            json!({"outcome": "selected", "optionId": "a1"})
        );
        assert_eq!(
            pick_option(Some(&options), false),
            json!({"outcome": "selected", "optionId": "r1"})
        );
        let only_always = json!([{"optionId": "a2", "kind": "allow_always"}]);
        assert_eq!(
            pick_option(Some(&only_always), true),
            json!({"outcome": "cancelled"}),
            "不替人“总是允许”"
        );
        assert_eq!(pick_option(None, false), json!({"outcome": "cancelled"}));
    }
}
