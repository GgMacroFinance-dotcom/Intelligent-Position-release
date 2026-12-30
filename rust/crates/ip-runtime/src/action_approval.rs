//! 高危操作先问人（`docs/ip/m2-spec.md` D-67）。
//!
//! ip.yaml 的 `action_approvals.roles.<岗位>` 列出这个岗位哪些操作要人批准，写法是 `工具名` 或 `工具名(参数)`，
//! 两处都能用 `*` 通配：`shell(git push*)`、`write_file(deploy/*)`、`mcp__pay__*`、Claude Code 的 `Bash(rm *)`。
//! 括号里比对的是主要参数：`command`、`cmd`、`path`、`file_path`、`url` 里第一个有的，都没有时比对整串 JSON 参数。
//!
//! 员工要做的操作对上任意一条时，这一轮停在那里：发一张审批卡片（控制台、App、Web Push、渠道都看得到），
//! 等人选批准或拒绝，批准才执行，拒绝或 [`ActionApprovalConfig::timeout`] 内没人选就不执行，告诉员工原因。
//! 卡片和等待都在内存里配对：进程重启或这一轮被叫停后再选，只在对话里记一句“那一轮已经结束，没有执行”。
//!
//! 管到的地方：内置循环的全部工具（`shell`、文件工具、组织工具、数据工具、MCP 工具）；外部引擎经 `/mcp`
//! 回调的组织工具和 MCP 工具；Claude Code 自己原本要人批准的操作（经 `--permission-prompt-tool` 交给
//! [`PROMPT_TOOL`]）；Antigravity 自己的操作、Codex 自己的命令（订阅或 API key，引擎经
//! [`crate::engine::ActionGate`] 在进程内问）。配置命令规则的 Codex 订阅岗位用独立登录，见 D-67。

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;

use ip_core::{
    ACTION_APPROVE, ACTION_DENY, Agent, Approval, ApprovalId, ApprovalOption, ApprovalState, ApprovalSubject, RoleId,
    ThreadId, now_ms,
};
use ip_models::ToolSpec;
use ip_tools::ToolOutput;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::{RuntimeEvent, Shared};

/// 经 `/mcp` 开放给 Claude Code 的权限提示工具（`--permission-prompt-tool mcp__ip__approve_action`）。
/// 只有配了规则的岗位才列出它。
pub const PROMPT_TOOL: &str = "approve_action";

/// 没写 `timeout_secs` 时等人多久。
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// 卡片里参数最多写多少字。
const MAX_DETAIL_CHARS: usize = 1500;

/// 比对括号里的参数时依次找这些键。
const MAIN_ARGS: [&str; 5] = ["command", "cmd", "path", "file_path", "url"];

/// ip.yaml 的 `action_approvals`。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionApprovalConfig {
    /// 等人选多久，到时按拒绝结掉。省略时 15 分钟。
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    /// 岗位 id → 要人批准的操作。
    #[serde(default)]
    pub roles: BTreeMap<RoleId, Vec<String>>,
}

impl ActionApprovalConfig {
    pub fn timeout(&self) -> Duration {
        self.timeout_secs
            .map_or(DEFAULT_TIMEOUT, |s| Duration::from_secs(s.max(1)))
    }

    /// 某个岗位的规则；没配时为空。
    pub fn rules_for(&self, role: &RoleId) -> Rules {
        Rules(
            self.roles
                .get(role)
                .map(|list| list.iter().filter_map(|r| Rule::parse(r).ok()).collect())
                .unwrap_or_default(),
        )
    }

    /// 启动时检查：规则写得对、`timeout_secs` 不是 0。岗位在不在由调用方查。
    pub fn validate(&self) -> Result<(), String> {
        if self.timeout_secs == Some(0) {
            return Err("action_approvals.timeout_secs 不能是 0".into());
        }
        for (role, list) in &self.roles {
            for rule in list {
                Rule::parse(rule).map_err(|e| format!("action_approvals.roles.{role} 里的 `{rule}`：{e}"))?;
            }
        }
        Ok(())
    }
}

/// 一条规则：工具名的通配，加可选的主要参数的通配。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    tool: String,
    arg: Option<String>,
}

impl Rule {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        let (tool, arg) = match s.find('(') {
            Some(i) => {
                let Some(inner) = s[i + 1..].strip_suffix(')') else {
                    return Err("括号没有配对，写成 工具名(参数)".into());
                };
                (s[..i].trim(), Some(inner.to_string()))
            }
            None => (s, None),
        };
        if tool.is_empty() {
            return Err("工具名不能为空".into());
        }
        if tool.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("工具名里不能有空白".into());
        }
        Ok(Self {
            tool: tool.to_string(),
            arg,
        })
    }

    /// 这次调用对不对得上。`args` 是工具的参数（JSON 对象或别的）。
    pub fn matches(&self, tool: &str, args: &Value) -> bool {
        if !glob(&self.tool, tool) {
            return false;
        }
        let Some(pattern) = &self.arg else { return true };
        glob(pattern, &main_arg(args))
    }
}

/// 一个岗位的全部规则。
#[derive(Clone, Debug, Default)]
pub struct Rules(Vec<Rule>);

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn matches(&self, tool: &str, args: &Value) -> bool {
        self.0.iter().any(|r| r.matches(tool, args))
    }
}

/// 主要参数：对象里第一个有的 [`MAIN_ARGS`]（字符串原样，别的转成 JSON），都没有时整个参数的 JSON。
fn main_arg(args: &Value) -> String {
    if let Some(obj) = args.as_object() {
        for key in MAIN_ARGS {
            match obj.get(key) {
                Some(Value::String(s)) => return s.clone(),
                Some(Value::Null) | None => {}
                Some(v) => return v.to_string(),
            }
        }
    }
    match args {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// `*` 匹配任意一串字符（含空串），别的字符原样比，整串都要对上。
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    // 经典的贪心回溯：记下最近一个 `*` 的位置和它吞到哪里。
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < t.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && p[i] == t[j] {
            i += 1;
            j += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&c| c == '*')
}

/// 人对一次操作的回答。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Approved { by: String },
    Denied { reason: String },
}

type Answers = HashMap<ApprovalId, oneshot::Sender<(u32, String)>>;

/// 正在等人选的卡片：卡片 id → 叫醒那一轮的通道。
#[derive(Default)]
pub(crate) struct Waiters(Mutex<WaitersState>);

#[derive(Default)]
struct WaitersState {
    waiting: Answers,
    /// 程序正在退出，不再等人。
    closed: bool,
}

impl Waiters {
    fn state(&self) -> std::sync::MutexGuard<'_, WaitersState> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 登记一张卡片；程序正在退出时不登记，回 false。
    fn insert(&self, id: ApprovalId, tx: oneshot::Sender<(u32, String)>) -> bool {
        let mut state = self.state();
        if !state.closed {
            state.waiting.insert(id, tx);
        }
        !state.closed
    }

    fn remove(&self, id: &ApprovalId) -> Option<oneshot::Sender<(u32, String)>> {
        self.state().waiting.remove(id)
    }

    /// 不再等人：正在等的都放掉，之后的登记不上。
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        state.waiting.clear();
    }

    /// 正在等的卡片数，测试和基准用。
    pub fn len(&self) -> usize {
        self.state().waiting.len()
    }
}

/// 这一轮被叫停（future 被丢掉）时把自己的等待撤掉，免得表越积越多。
struct Waiting<'a> {
    waiters: &'a Waiters,
    id: ApprovalId,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.waiters.remove(&self.id);
    }
}

impl Shared {
    /// 岗位要不要先问人再做这件事；要的话发卡片、等人选。不用问时直接回批准。
    pub(crate) async fn check_action(&self, me: &Agent, thread: &ThreadId, tool: &str, args: &Value) -> Decision {
        let rules = self.config.action_approvals.rules_for(&me.role);
        if !rules.matches(tool, args) {
            return Decision::Approved { by: String::new() };
        }
        self.ask_action(me, thread, tool, args).await
    }

    /// 发卡片，等人选或超时。
    pub(crate) async fn ask_action(&self, me: &Agent, thread: &ThreadId, tool: &str, args: &Value) -> Decision {
        let detail = clip(&detail(args), MAX_DETAIL_CHARS);
        self.ask_with(me, thread, tool, |wait| {
            format!("要做的操作：{tool}\n参数：{detail}\n{wait}内没人选就不执行。")
        })
        .await
    }

    /// 同上，卡片的正文由 `reason` 写，参数是带单位的实际等待时长。
    pub(crate) async fn ask_with(
        &self,
        me: &Agent,
        thread: &ThreadId,
        tool: &str,
        reason: impl FnOnce(&str) -> String,
    ) -> Decision {
        let timeout = self.config.action_approvals.timeout();
        let seconds = timeout.as_secs();
        let wait = if seconds.is_multiple_of(60) {
            format!("{} 分钟", seconds / 60)
        } else {
            format!("{seconds} 秒")
        };
        let approval = Approval {
            id: ApprovalId::new(),
            question: format!("{} 要执行 {tool}，批准吗？", me.name),
            options: vec![
                ApprovalOption {
                    label: "批准".into(),
                    consequence: "执行这一次，员工接着做".into(),
                },
                ApprovalOption {
                    label: "拒绝".into(),
                    consequence: "不执行，员工会被告知你拒绝了".into(),
                },
            ],
            recommended: None,
            reason: reason(&wait),
            subject: ApprovalSubject::ActionApproval {
                agent_id: me.id.clone(),
                thread_id: thread.clone(),
                tool: tool.to_string(),
            },
            state: ApprovalState::Pending,
            created_at_ms: now_ms(),
        };
        let id = approval.id.clone();
        // 先登记再发卡片：卡片一发出去人就可能选了。
        let (tx, rx) = oneshot::channel();
        if !self.action_waiters.insert(id.clone(), tx) {
            return closing();
        }
        let _waiting = Waiting {
            waiters: &self.action_waiters,
            id: id.clone(),
        };
        if let Err(e) = self.open_approval(approval).await {
            return Decision::Denied {
                reason: format!("没能发出审批卡片（{e}），这个操作没有执行"),
            };
        }
        tracing::info!(agent = %me.id, thread = %thread, tool, approval = %id, "高危操作等人批准");
        let answer = match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(answer)) => Some(answer),
            // 发送端没了只会是进程在收尾。
            Ok(Err(_)) => return closing(),
            Err(_) => self.expire(&id, &format!("{wait}没人选，自动拒绝")).await,
        };
        match answer {
            Some((ACTION_APPROVE, by)) => Decision::Approved { by },
            Some((_, by)) if by.is_empty() => Decision::Denied {
                reason: format!("{wait}内没人批准，这个操作没有执行"),
            },
            Some((_, by)) => Decision::Denied {
                reason: format!("{by} 拒绝了这个操作，没有执行"),
            },
            None => Decision::Denied {
                reason: format!("{wait}内没人批准，这个操作没有执行"),
            },
        }
    }

    /// 超时：把卡片按拒绝结掉。正好有人刚选了的话以人选的为准。
    async fn expire(&self, id: &ApprovalId, by: &str) -> Option<(u32, String)> {
        match self.store.resolve_approval(id, ACTION_DENY, by).await {
            Ok(approval) => {
                self.emit(RuntimeEvent::ApprovalChanged { approval });
                Some((ACTION_DENY, String::new()))
            }
            Err(e) => match self.store.approval(id).await {
                Ok(Some(Approval {
                    state: ApprovalState::Resolved { choice, by, .. },
                    ..
                })) => Some((choice, by)),
                _ => {
                    tracing::warn!(approval = %id, error = %e, "超时结掉审批卡片失败");
                    None
                }
            },
        }
    }

    /// 人选了一张高危操作卡片：叫醒还在等的那一轮。那一轮已经不在了（叫停、超时、重启）时回 false。
    pub(crate) fn answer_action(&self, approval: &Approval) -> bool {
        let ApprovalState::Resolved { choice, by, .. } = &approval.state else {
            return false;
        };
        match self.action_waiters.remove(&approval.id) {
            Some(tx) => tx.send((*choice, by.clone())).is_ok(),
            None => false,
        }
    }

    /// Claude Code 的权限提示（`--permission-prompt-tool`）：参数是 `{tool_name, input, tool_use_id?}`，
    /// 回 `{"behavior":"allow","updatedInput":…}` 或 `{"behavior":"deny","message":…}` 的 JSON 文字。
    /// 对上规则的问人；对不上的照旧拒绝，和没开这项时 `--permission-prompts none` 一样。
    pub(crate) async fn permission_prompt(&self, me: &Agent, thread: &ThreadId, arguments: &str) -> ToolOutput {
        #[derive(Deserialize)]
        struct Prompt {
            tool_name: String,
            #[serde(default)]
            input: Value,
        }
        let prompt: Prompt = match serde_json::from_str(arguments) {
            Ok(p) => p,
            Err(e) => return ToolOutput::err(format!("{PROMPT_TOOL} 的参数不对：{e}")),
        };
        let rules = self.config.action_approvals.rules_for(&me.role);
        let decision = if rules.matches(&prompt.tool_name, &prompt.input) {
            self.ask_action(me, thread, &prompt.tool_name, &prompt.input).await
        } else {
            Decision::Denied {
                reason: format!(
                    "{} 不在这个岗位可以请人批准的操作里（ip.yaml 的 action_approvals），照旧拒绝",
                    prompt.tool_name
                ),
            }
        };
        let reply = match decision {
            Decision::Approved { .. } => json!({"behavior": "allow", "updatedInput": prompt.input}),
            Decision::Denied { reason } => json!({"behavior": "deny", "message": reason}),
        };
        ToolOutput::ok(reply.to_string())
    }
}

fn closing() -> Decision {
    Decision::Denied {
        reason: "程序正在退出，没人能批准，这个操作没有执行".into(),
    }
}

/// [`PROMPT_TOOL`] 的定义。Claude Code 自己调它，员工不用。
pub fn prompt_spec() -> ToolSpec {
    ToolSpec {
        name: PROMPT_TOOL.into(),
        description: "系统内部用：Claude Code 要做需要人批准的操作时由它自己调用，发卡片请人批准。不要直接调用。"
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "tool_name": {"type": "string"},
                "input": {"type": "object"},
                "tool_use_id": {"type": "string"}
            },
            "required": ["tool_name", "input"]
        }),
    }
}

/// 参数写进卡片的样子：主要参数单独写，不然整串 JSON。
fn detail(args: &Value) -> String {
    let main = main_arg(args);
    if main.is_empty() { "（无）".into() } else { main }
}

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}……（省略 {} 字）", &s[..i], s[i..].chars().count()),
        None => s.to_string(),
    }
}

/// 拒绝时交给员工的工具结果。
pub(crate) fn denied(reason: &str) -> ToolOutput {
    ToolOutput::err(format!(
        "{reason}。不要换个写法再试同一件事；需要的话用 ask_human 问人怎么办，或者换不需要这个操作的做法。"
    ))
}
