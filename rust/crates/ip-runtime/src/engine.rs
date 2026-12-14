//! 外部引擎接口（`docs/ip/m2-spec.md` D-20）。
//!
//! 一轮工作默认由内置循环完成：拼提示词 → 调模型 → 执行工具 → 写回。岗位也可以把这一轮交给
//! 外部引擎（如 Codex），引擎有自己的工具循环，通过 [`TurnContext::mcp`] 回调 ip 的组织工具。
//! 运行时负责引擎前后的事：查预算、挑出上一轮之后的新消息、签发本轮令牌、记账、保存会话；
//! 引擎只管跑这一轮，并把过程写回对话。失败照旧走“这轮失败”和“任务受阻”。

use std::path::Path;
use std::time::Duration;

use ip_core::{Agent, Body, Role, ThreadId};
use ip_models::Usage;
use serde_json::Value;

pub use ip_mcp::server::BoxFuture;

/// 本轮的 MCP 入口：引擎带着令牌调 `url` 上的组织工具（D-17、D-18）。
#[derive(Clone, Debug)]
pub struct McpGrant {
    pub url: String,
    pub token: String,
}

/// 引擎跑一轮需要的全部信息。
pub struct TurnContext<'a> {
    pub agent: &'a Agent,
    pub role: &'a Role,
    pub thread: &'a ThreadId,
    /// 员工的工作目录；没有工具箱的员工为 `None`。
    pub workspace: Option<&'a Path>,
    /// 引擎在这个对话里已有的会话。为 `None` 时是第一轮，要把 `system_prompt` 一并交给引擎。
    pub session: Option<&'a str>,
    /// `session` 到上一轮为止累计报告的用量；没有会话时全是 0。
    /// 续接时报累计用量的引擎（Codex）用它算出这一轮的差值，见 [`TurnReport::session_usage`]。
    pub session_usage: Usage,
    /// 组织规则、岗位说明、同事名单，和内置循环用的一样。
    pub system_prompt: &'a str,
    /// 上一轮之后对话里的新消息（不含引擎自己写的），已整理成文字。引擎没见过员工之前做的事时
    /// （换了引擎，或中间有内置循环做过），前面有一份交接摘要，员工之前的回复也按先后放在里面（D-66）。
    pub input: &'a str,
    /// 没有挂 MCP 服务端（比如不经 `ip serve` 运行的测试）时为 `None`。
    pub mcp: Option<McpGrant>,
    /// 这个岗位配了先问人的操作（D-67）、又有 MCP 入口时是等人的时限：引擎原本要人批准的操作改交给
    /// `/mcp` 上的 [`crate::action_approval::PROMPT_TOOL`]，由它发卡片等人选。`None` 时照旧一律拒绝。
    pub approval_prompt: Option<Duration>,
    /// 这个岗位配了先问人的操作（D-67）时有：引擎自己发起的操作（Antigravity 的权限请求、Codex 的命令审批）
    /// 由引擎在进程内问它，对上规则的发卡片等人选（backlog E-20）。没配规则时为 `None`。
    pub actions: Option<&'a dyn ActionGate>,
    /// 往对话里写消息。
    pub sink: &'a dyn TurnSink,
}

/// 引擎自己发起的操作先问人（D-67，backlog E-20）。工具名用记进对话时的名字（如 `antigravity.execute`、
/// `codex.shell`），参数是 JSON；对上 `action_approvals` 里这个岗位的规则才问人。
pub trait ActionGate: Send + Sync {
    /// 这个操作对不对得上规则。
    fn needs(&self, tool: &str, args: &Value) -> bool;
    /// 发卡片等人选。批准回 `Ok(批准人)`，拒绝、超时、发不出卡片回 `Err(原因)`。不检查规则，调用方先用 [`Self::needs`]。
    fn ask<'a>(&'a self, tool: &'a str, args: &'a Value) -> BoxFuture<'a, Result<String, String>>;
}

/// 引擎把这一轮的过程写回对话的通道。
pub trait TurnSink: Send + Sync {
    /// 以这位员工的名义写一条消息（文字、工具调用或工具结果），写进存储并广播。
    fn append(&self, body: Body) -> BoxFuture<'_, Result<(), String>>;
}

/// 一轮的结果。即使失败，也要如实报告已经产生的用量，好记账。
#[derive(Clone, Debug, Default)]
pub struct TurnReport {
    /// 引擎内部的步数（工具调用加回复的条数），只用于展示。
    pub steps: u32,
    /// 这一轮自己的用量，不含会话里以前几轮的。记账和计费都用它。
    pub usage: Usage,
    pub cost_usd: f64,
    /// 会话到这一轮为止的累计用量，存进引擎会话表，下一轮经 [`TurnContext::session_usage`] 交回来。
    /// `None` 表示这一轮没拿到用量（比如进程没起来），已存的累计值保持不变。
    pub session_usage: Option<Usage>,
    /// 引擎的会话 id（新开或沿用），下一轮用它续接。
    pub session_id: Option<String>,
    /// 这一轮失败的原因；`None` 表示成功。
    pub error: Option<String>,
}

/// 一种外部引擎。
pub trait Engine: Send + Sync + 'static {
    /// 种类名，如 `codex`，写进引擎会话表。换了引擎种类时旧会话不再续接。
    fn kind(&self) -> &str;
    /// 一轮最长多久；本轮令牌的期限据此确定。
    fn turn_timeout(&self) -> Duration;
    fn turn<'a>(&'a self, ctx: TurnContext<'a>) -> BoxFuture<'a, TurnReport>;
    /// 写进引擎会话表、续接时比对的种类名。登录方式不同（API key 和订阅）时会话记录存在不同的目录，
    /// 换了登录方式旧会话就不再续接（D-64）。默认和 [`Engine::kind`] 一样。
    fn session_kind(&self) -> &str {
        self.kind()
    }
    /// 用部署主人的订阅跑时只能为主人工作（D-64）：返回主人在外部渠道里的身份（`<渠道>:<用户 id>`），
    /// 控制台的人一律算主人。`None` 表示不限（用 API key 时）。
    fn owners(&self) -> Option<&[String]> {
        None
    }
}
