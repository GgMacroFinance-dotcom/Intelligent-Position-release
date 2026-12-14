//! 外部引擎：把一个岗位的每一轮工作交给外部的编程智能体（`docs/ip/m2-spec.md` 第 6 节）。
//!
//! 有 Codex（D-20 到 D-25）、Claude Code（D-36）和 Google Antigravity（D-65，经 ACP）三种。每轮起一个进程，跑完就退出，空闲员工不占进程；
//! 同一对话的后续几轮续接引擎自己的会话。引擎有自己的 shell 和改文件工具；ip 的组织工具通过 `/mcp`
//! 开放给它，用本轮令牌鉴权。两种引擎共用 [`process`] 里的进程管理，只是参数和输出格式不同。
//!
//! 命令行参数和输出格式按 2026-11 的版本写成，各版本略有出入，换版本时要核对一遍。
//! 不认识的输出事件只打调试日志，不会让一轮失败。

mod acp;
pub mod antigravity;
mod claude_code;
mod codex;
pub mod codex_app;
mod process;
pub mod subscription;

pub use antigravity::{AntigravityAccess, AntigravityConfig, AntigravityEngine};
pub use claude_code::{ClaudeCodeAccess, ClaudeCodeConfig, ClaudeCodeEngine};
pub use codex::{CodexConfig, CodexEngine, CodexSandbox, check_rules as check_codex_rules};
pub use subscription::{Auth, AuthMode, CliKind, Subscription};

use serde::Deserialize;

/// `ip.yaml` 里 `engines` 下的一项：某个岗位用哪种外部引擎、怎么配置。
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineConfig {
    Codex(CodexConfig),
    ClaudeCode(ClaudeCodeConfig),
    Antigravity(AntigravityConfig),
}

impl EngineConfig {
    /// 给人看的名字，用在 `ip check` 和日志里。
    pub fn label(&self) -> &'static str {
        match self {
            Self::Codex(_) => "Codex",
            Self::ClaudeCode(_) => "Claude Code",
            Self::Antigravity(_) => "Antigravity",
        }
    }

    /// 可执行文件。
    pub fn command(&self) -> &str {
        match self {
            Self::Codex(c) => &c.command,
            Self::ClaudeCode(c) => &c.command,
            Self::Antigravity(c) => &c.command,
        }
    }

    /// 计费用的价格；没配时这个岗位的引擎用量不计费。
    pub fn price(&self) -> Option<&ip_models::Price> {
        match self {
            Self::Codex(c) => c.price.as_ref(),
            Self::ClaudeCode(c) => c.price.as_ref(),
            Self::Antigravity(_) => None,
        }
    }

    /// 存放 API key 的环境变量名。用订阅时没有。
    pub fn api_key_env(&self) -> Option<&str> {
        match self {
            Self::Codex(c) => c.api_key_env.as_deref(),
            Self::ClaudeCode(c) => c.api_key_env.as_deref(),
            Self::Antigravity(_) => None,
        }
    }

    /// 用 API key 还是部署主人的订阅（D-64）。
    pub fn auth(&self) -> AuthMode {
        match self {
            Self::Codex(c) => c.auth,
            Self::ClaudeCode(c) => c.auth,
            Self::Antigravity(c) => c.auth,
        }
    }

    /// 是哪一种官方 CLI。
    pub fn cli_kind(&self) -> CliKind {
        match self {
            Self::Codex(_) => CliKind::Codex,
            Self::ClaudeCode(_) => CliKind::ClaudeCode,
            Self::Antigravity(_) => CliKind::Antigravity,
        }
    }

    /// 反序列化之外的检查（交给命令行的值、登录方式和其他字段搭不搭）。
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Codex(c) => c.validate(),
            Self::ClaudeCode(c) => c.validate(),
            Self::Antigravity(c) => c.validate(),
        }
    }
}
