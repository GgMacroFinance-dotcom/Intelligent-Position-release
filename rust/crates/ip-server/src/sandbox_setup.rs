//! 按 `sandbox` 配置准备内置 shell 的沙箱和外部引擎的外层沙箱（D-73）。`ip serve` 和 `ip check` 共用。

use std::path::{Path, PathBuf};

use ip_tools::{EngineJail, Sandbox, SandboxError};

use crate::config::{Config, SandboxMode};

/// 自检和启动日志使用同一条提示。Windows 的 ToB 服务默认拒绝执行无隔离的 shell。
pub(crate) fn no_sandbox_warning(config: &Config) -> &'static str {
    if cfg!(windows) && !config.unisolated_shell {
        "无隔离模式（sandbox.mode: none）：Windows 上默认不执行员工的 shell 命令"
    } else {
        "无隔离模式（sandbox.mode: none）：员工的 shell 命令以服务账号权限直接运行，没有沙箱网络隔离和每条命令的资源上限。仅限无敏感数据的一次性调试环境"
    }
}

pub(crate) const SANDBOX_HELP: &str =
    "请检查 Linux 的 bubblewrap 安装与运行权限，或在 macOS 上使用 seatbelt 并检查 sandbox-exec";

/// 内置 shell 的沙箱。`mode: none` 时返回 `Sandbox::None`。
pub async fn tool_sandbox(config: &Config) -> Result<Sandbox, SandboxError> {
    let s = &config.sandbox;
    match s.mode {
        SandboxMode::Bubblewrap => Sandbox::bubblewrap(s.network, &s.limits.resolve()).await,
        SandboxMode::Seatbelt => Sandbox::seatbelt(s.network, &s.limits.resolve(), vec![data_dir(config)]).await,
        SandboxMode::None => Ok(Sandbox::None),
    }
}

/// 外部引擎的外层沙箱：`mode: bubblewrap` 且 `engines` 没关时包 bubblewrap，否则不包。
/// 没配外部引擎时不包，也不起 bwrap 试。
pub async fn engine_jail(config: &Config) -> Result<EngineJail, SandboxError> {
    if config.engines.is_empty() || !wants_engine_jail(config) {
        return Ok(EngineJail::None);
    }
    EngineJail::bubblewrap(engine_hidden(config), config.sandbox.engine_read_paths.clone()).await
}

/// 配置要不要给外部引擎包外层。
pub fn wants_engine_jail(config: &Config) -> bool {
    config.sandbox.mode == SandboxMode::Bubblewrap && config.sandbox.engines
}

/// 外层里藏起来的路径：数据目录（别的员工的工作目录、引擎目录、订阅目录）、服务的工作目录和 `HOME`、用户目录等。
fn engine_hidden(config: &Config) -> Vec<PathBuf> {
    let cwd = std::env::current_dir().ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    EngineJail::default_hidden(&data_dir(config), cwd.as_deref(), home.as_deref())
}

/// 数据目录的绝对路径。还不存在时按原样返回（沙箱会跳过不存在的路径）。
fn data_dir(config: &Config) -> PathBuf {
    let d: &Path = &config.data_dir;
    std::fs::canonicalize(d).unwrap_or_else(|_| {
        std::env::current_dir()
            .map(|c| c.join(d))
            .unwrap_or_else(|_| d.to_path_buf())
    })
}
