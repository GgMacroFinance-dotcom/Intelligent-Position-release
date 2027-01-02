//! `ip desktop`：桌面版的内核（`docs/ip/desktop.md` 第 4 节）。一个进程、一个数据目录：员工运行时和团队上下文都在里面，
//! 数据放 SQLite，只听本机，App 拉起它、关掉它的标准输入让它退出。
//!
//! 和 `ip serve` 不一样的地方都在这个目录里：
//!
//! - `home.rs`：数据目录、锁、迁移前的备份；
//! - `settings.rs`：读 `ip.yaml` 和 App 选的模型；
//! - `team.rs`：编在进程里的团队上下文和审核页；
//! - `tools.rs`：用户在“工具”页接的 MCP 服务器。
//!
//! 标准输出、日志、盯标准输入在 `ip-cli` 的 `desktop.rs`。

pub mod backup;
mod home;
mod pricing;
mod settings;
#[cfg(windows)]
pub(crate) mod status;
mod team;
mod tools;

use std::future::Future;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use ip_store::{Store, StoreError};
use ip_tools::{CommandLimits, Sandbox};
use serde::Serialize;
use tokio::net::TcpListener;

pub(crate) use backup::routes as backup_routes;
pub use home::Home;
pub(crate) use team::Team;
pub use tools::TOOLS_ENV;
pub(crate) use tools::{Tools, routes as tool_routes};

use crate::App;
use crate::app::Host;
use crate::pack::{BackupFn, Importer};

/// 桌面版（App 和它带的内核）的版本号，和 ToB 的内核（`rust/Cargo.toml`）各走各的（`docs/ip/desktop.md` 4.2）。
/// 用 `apps/flutter/tool/package/version.sh <新版本>` 改，它把 App 里写的也一起改掉。
pub const VERSION: &str = "0.0.1";

/// App 选的模型放在这个环境变量里（`docs/ip/desktop.md` 4.1）。
pub const MODEL_ENV: &str = "OPENIP_MODEL";

/// App 经环境变量交给内核的设置，原文。
#[derive(Clone, Debug, Default)]
pub struct Given {
    /// [`MODEL_ENV`] 的内容。
    pub model: Option<String>,
    /// [`TOOLS_ENV`] 的内容。
    pub tools: Option<String>,
}

impl Given {
    pub fn from_env() -> Self {
        Self {
            model: std::env::var(MODEL_ENV).ok(),
            tools: std::env::var(TOOLS_ENV).ok(),
        }
    }
}

/// 退出时最多等正在做的一轮这么久，和 `ip local` 一致。
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(60);
/// 员工都停了以后，再等还没断开的连接这么久（开着审核页的浏览器不会自己断）。
const CONNECTIONS_TIMEOUT: Duration = Duration::from_secs(1);

/// 起不来的原因。`code` 给 App 认，`message` 给人看，App 照原样显示。
#[derive(Debug, Serialize)]
pub struct StartError {
    #[serde(rename = "error")]
    pub code: &'static str,
    pub message: String,
}

impl StartError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// 数据目录建不了、写不了。
    pub(crate) fn home(message: impl Into<String>) -> Self {
        Self::new("home_unusable", message)
    }

    pub(crate) fn locked(message: impl Into<String>) -> Self {
        Self::new("home_locked", message)
    }

    pub(crate) fn db(message: impl Into<String>) -> Self {
        Self::new("db_open_failed", message)
    }

    pub(crate) fn db_newer(message: impl Into<String>) -> Self {
        Self::new("db_newer", message)
    }

    pub(crate) fn config(message: impl Into<String>) -> Self {
        Self::new("config_invalid", message)
    }

    pub(crate) fn model_key(message: impl Into<String>) -> Self {
        Self::new("model_key_missing", message)
    }
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for StartError {}

/// 就绪以后告诉 App 的，写成标准输出的那一行。里面有令牌，不能进日志，所以没有 `Debug`。
#[derive(Serialize)]
pub struct Ready {
    pub ready: u32,
    pub port: u16,
    /// 32 字节随机数，十六进制。每次启动都换。
    pub token: String,
    pub version: &'static str,
    pub protocol: u32,
    pub shell_approval: ShellApproval,
}

/// 员工的 shell 命令什么时候先问人（`docs/ip/desktop.md` 6.2），引导页用它说明这台电脑有没有隔离。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellApproval {
    /// 没有隔离，每条都问。
    EveryCommand,
    /// 有隔离，高危的才问。
    HighRisk,
}

/// 起好了、还没开始接请求的内核。
pub(crate) struct Kernel {
    pub app: App,
    pub listener: TcpListener,
    pub ready: Ready,
}

/// 启动，就绪时调一次 `on_ready`，一直服务到 `stop` 完成，然后正常停下（正在做的一轮最多等 60 秒）。
///
/// 模型 key、工具的令牌从环境变量读，别的都在 `given` 里。
pub async fn run(
    home: &Home,
    given: Given,
    on_ready: impl FnOnce(&Ready),
    stop: impl Future<Output = ()>,
) -> Result<(), StartError> {
    let Kernel { app, listener, ready } = start(home, &given).await?;
    app.start_background();
    let (closing, closed) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, crate::router(Some(app.clone()))).with_graceful_shutdown(async {
        let _ = closed.await;
    });
    let mut server = tokio::spawn(server.into_future());
    tracing::info!(port = ready.port, version = ready.version, "桌面版内核已就绪");
    on_ready(&ready);

    tokio::select! {
        () = stop => tracing::info!("开始退出"),
        result = &mut server => tracing::error!(?result, "本机服务自己停了，退出"),
    }
    let _ = closing.send(());
    app.close();
    app.runtime().stop_asking().await;
    if tokio::time::timeout(SHUTDOWN_TIMEOUT, app.shutdown()).await.is_err() {
        tracing::warn!("{} 秒没做完，不等了", SHUTDOWN_TIMEOUT.as_secs());
    }
    if let Some(team) = &app.team {
        team.flush().await;
    }
    let _ = tokio::time::timeout(CONNECTIONS_TIMEOUT, server).await;
    tracing::info!("已退出");
    Ok(())
}

pub(crate) async fn start(home: &Home, given: &Given) -> Result<Kernel, StartError> {
    if backup::apply_pending_restore(home.dir())? {
        tracing::info!("已从待应用的备份恢复工作区");
    }
    let config = settings::load(home.dir(), given.model.as_deref())?;
    let tools = Tools::load(given.tools.as_deref(), &config.mcp_servers)?;
    home.prepare_databases().await?;
    // 两个库互不相干，沙箱要起一个子进程试，一起做。
    let (store, team, sandbox) = tokio::join!(
        Store::open_sqlite(home.database()),
        Team::open(home.team_database(), home.context_repo()),
        sandbox(home),
    );
    let store = store.map_err(|e| match e {
        StoreError::SchemaTooNew { .. } => StartError::db_newer(e.to_string()),
        e => StartError::db(format!("{}：{e}", home.database().display())),
    })?;
    let team = Arc::new(team?);
    let reviewer = team.reviewer()?;
    // 上次导入断在一半：两个库对不上，先退回导入以前。
    if crate::pack::recover(&store, Some(&reviewer))
        .await
        .map_err(|e| StartError::db(format!("上次导入 I.P. 包没做完，也没能退回：{e}")))?
    {
        tracing::warn!("上次导入 I.P. 包断在一半，已经退回导入以前的样子");
    }
    let (effective, overlay) = crate::org_admin::merge_strictly(&config, &store)
        .await
        .map_err(StartError::config)?;
    settings::check(&effective)?;
    let models = crate::app::models(&effective).map_err(|e| StartError::config(format!("{e:#}")))?;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|e| StartError::home(format!("在本机开不了端口：{e}")))?;
    let addr = listener
        .local_addr()
        .map_err(|e| StartError::home(format!("在本机开不了端口：{e}")))?;
    team.set_address(addr);

    let token = random_token();
    let shell_approval = if sandbox.is_isolated() {
        ShellApproval::HighRisk
    } else {
        ShellApproval::EveryCommand
    };
    let host = Host {
        token: Some(token.clone()),
        store,
        sandbox,
        effective,
        overlay,
        team: Some(team),
        tools: Some(tools),
    };
    let app = App::assemble(&config, models, host)
        .await
        .map_err(|e| StartError::config(format!("{e:#}")))?
        .with_pack_import(Importer::new(reviewer, home.context_repo(), import_backup(home)));
    app.runtime().set_mcp_url(crate::mcp_url(addr));
    Ok(Kernel {
        app,
        listener,
        ready: Ready {
            ready: 1,
            port: addr.port(),
            token,
            version: VERSION,
            protocol: crate::events::PROTOCOL_VERSION,
            shell_approval,
        },
    })
}

/// 导入 I.P. 包前备份，回备份放在哪。
fn import_backup(home: &Home) -> BackupFn {
    let dir = home.dir().to_path_buf();
    Box::new(move || {
        let dir = dir.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || home::back_up_before_import(&dir))
                .await
                .map_err(|e| e.to_string())?
                .map(|to| to.display().to_string())
        })
    })
}

/// 按系统选隔离，不看配置（`docs/ip/desktop.md` 6.2）。起不来时不隔离，由硬规则保证每条命令都先问人。
async fn sandbox(home: &Home) -> Sandbox {
    let limits = CommandLimits::default();
    let sandbox = if cfg!(target_os = "macos") {
        // 整个数据目录都藏起来，只露出员工自己的工作目录。
        Sandbox::seatbelt(false, &limits, vec![home.dir().to_path_buf()]).await
    } else if cfg!(target_os = "linux") {
        Sandbox::bubblewrap(false, &limits).await
    } else {
        return Sandbox::None;
    };
    sandbox.unwrap_or_else(|e| {
        tracing::warn!("这台电脑上隔离不了员工的命令：{e}");
        Sandbox::None
    })
}

/// 32 字节随机数，十六进制。
fn random_token() -> String {
    let mut bytes = [0u8; 32];
    aws_lc_rs::rand::fill(&mut bytes).expect("系统的随机数用不了");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
