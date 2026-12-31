//! 接团队上下文系统（Team Context Management System，简称 TCMS，`docs/ip/team-context.md`）。
//!
//! TCMS 是一个独立的 MCP 服务（`tcms serve`），每个岗位用自己的令牌连上去，令牌决定这个岗位能看哪些范围。
//! I.P. 这边只做三件事：
//!
//! 1. 每轮开头调一次 `context_get`，把固定前缀（规则和常驻条目）放进系统提示词，紧跟在组织规则后面；
//! 2. 按任务挑的那部分放在对话开头。同一个对话第一次取到以后就不再换（进程里记着），对话前面的内容不变，
//!    提示词缓存能命中；进程重启后按对话里的第一条消息重新取；
//! 3. 员工用 TCMS 的 `context_search`、`context_read`、`context_propose`，它们就是 `mcp_servers` 里那一项的
//!    MCP 工具。`context_get`、`context_changes` 由 harness 调，不给模型。
//!
//! 另外（2026-12-09，TCMS `docs/spec.md` 4.4、第 5 节）：每个员工在每个对话里记着手上有哪些条目（`seen`，
//! 存在库里），每轮取包时带上；对话中途条目变了，TCMS 给一段更新说明，追加成一条新消息，插在取包时对话里
//! 最后一条消息后面，系统提示词和对话开头不动。调 `context_get`、转发 `context_read`、`context_propose` 时，
//! 请求的 `_meta` 里写上对话 id（`tcms/conversation`）。
//!
//! 桌面版没有 `tcms serve`：TCMS 编在同一个进程里，经 [`LocalTeam`] 直接调（`docs/ip/desktop.md` 8.2）。做法和上面
//! 一样，只是不走 MCP、不用令牌，每个岗位都接，工具名不带 `mcp__<服务器>__` 前缀。
//!
//! TCMS 连不上或出错时，这一轮不带团队上下文，照常进行，下一轮再试；库里的 `seen` 不动。

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ip_core::{Agent, Author, Body, Message, MessageId, RoleId, ThreadId};
use ip_mcp::McpHub;
use ip_mcp::server::BoxFuture;
use ip_models::ToolSpec;
use ip_store::Store;
use ip_tools::ToolOutput;
use serde::{Deserialize, Serialize};

/// `ip.yaml` 的 `team_context`。
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamContextConfig {
    /// 整个包（固定前缀加按任务挑的部分）的 token 预算，按字符数估。默认 4000。
    #[serde(default = "default_budget")]
    pub budget_tokens: u32,
    /// 接上的岗位：岗位 id → 这个岗位怎么连。
    #[serde(default)]
    pub roles: BTreeMap<RoleId, TeamRole>,
}

impl Default for TeamContextConfig {
    fn default() -> Self {
        Self {
            budget_tokens: default_budget(),
            roles: BTreeMap::new(),
        }
    }
}

fn default_budget() -> u32 {
    4000
}

/// TCMS 允许的预算范围（`context_get` 的 `budget_tokens`）。
pub const BUDGET_RANGE: std::ops::RangeInclusive<u32> = 100..=200_000;

/// 一个岗位怎么连 TCMS。
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamRole {
    /// `mcp_servers` 里接 TCMS 的那一项，带的是这个岗位的令牌（`tcms token add --role ...` 发的），
    /// 只能给这一个岗位用。
    pub server: String,
    /// 在 TCMS 里的岗位名，要和令牌一致；省略时用 I.P. 的岗位 id。
    #[serde(default)]
    pub role: Option<String>,
    /// 在 TCMS 里的团队，可以不写（TCMS 按 `teams.yaml` 查）；写了要和令牌一致。
    #[serde(default)]
    pub team: Option<String>,
    /// 把岗位记忆里对整个团队都成立的内容提给 TCMS，写进 `team:<团队>`，人批准以后才生效
    /// （[`crate::memory::share`]）。要写 `team`、要开岗位记忆。默认不开：每有新的一版岗位记忆，多调一次模型。
    #[serde(default)]
    pub share_memory: bool,
}

/// 由 harness 调、不给模型的工具。
pub const HIDDEN_TOOLS: [&str; 2] = ["context_get", "context_changes"];

/// 员工看到的工具名（`mcp__<服务器>__<工具>`）。
pub fn tool_name(server: &str, tool: &str) -> String {
    format!("mcp__{server}__{tool}")
}

/// 编在同一个进程里的团队上下文。实现方按员工的岗位给身份（哪个团队由它查），员工和模型都改不了。
///
/// 这里没有批准提议的方法：批准只能由人做，不能经过员工这条路。
pub trait TeamBackend: Send + Sync {
    /// TCMS 的工具定义，名字不带前缀；[`HIDDEN_TOOLS`] 由调用方去掉。
    fn specs(&self) -> Vec<ToolSpec>;

    /// 内嵌仓库为岗位指定的团队，用于限制自动提议的范围。
    fn team_for_role(&self, role: &RoleId) -> Option<String>;

    /// 以这个员工的身份调一个工具。`conversation` 是对话 id。成功时是 JSON，出错时是一句给模型看的话。
    fn call<'a>(
        &'a self,
        me: &'a Agent,
        conversation: &'a str,
        tool: &'a str,
        args: serde_json::Map<String, serde_json::Value>,
    ) -> BoxFuture<'a, Result<serde_json::Value, String>>;
}

/// [`TeamBackend`] 的句柄，放在运行时参数里。有它时不看 [`TeamContextConfig::roles`]。
#[derive(Clone)]
pub struct LocalTeam(pub Arc<dyn TeamBackend>);

impl std::fmt::Debug for LocalTeam {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalTeam")
    }
}

impl LocalTeam {
    /// 给模型看的工具。
    pub(crate) fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.0.specs();
        specs.retain(|s| !HIDDEN_TOOLS.contains(&s.name.as_str()));
        specs
    }

    /// 模型调的工具；不是团队上下文的工具时返回 `None`。
    pub(crate) async fn call(
        &self,
        store: &Store,
        me: &Agent,
        thread: &ThreadId,
        name: &str,
        arguments: &str,
    ) -> Option<ToolOutput> {
        if !self.specs().iter().any(|s| s.name == name) {
            return None;
        }
        let args = if arguments.trim().is_empty() { "{}" } else { arguments };
        let args = match serde_json::from_str(args) {
            Ok(args) => args,
            Err(e) => return Some(ToolOutput::err(format!("{name} 的参数不合法：{e}"))),
        };
        Some(match self.0.call(me, thread.as_str(), name, args).await {
            Ok(value) => {
                let output = value.to_string();
                if name == "context_propose" {
                    record_proposal(store, me, thread, &output).await;
                }
                ToolOutput::ok(output)
            }
            Err(e) => ToolOutput::err(e),
        })
    }
}

/// 这一轮从哪里取团队上下文。
#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    /// 经 MCP 连 `tcms serve`；`None` 是一个 MCP 服务器都没有。
    Mcp(Option<&'a McpHub>),
    /// 编在同一个进程里。
    Local(&'a LocalTeam),
}

/// 交给 TCMS 的任务描述最多多少字（TCMS 自己的上限是 2 万）。
const MAX_TASK_CHARS: usize = 4000;
/// 取包最多等多久。本机的 `tcms serve` 一般十几毫秒；超时就这一轮不带。
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// 进程里最多记多少个对话的“按任务挑的部分”。满了就清空重来，被清掉的对话下一轮重新取。
const MAX_CACHED_THREADS: usize = 4096;
/// 一个对话里最多留多少段更新说明，多了丢最早的。
const MAX_UPDATES: usize = 20;
/// 一个对话里最多记多少个还没看到结果的提议（TCMS 的 `seen_proposals` 最多 100 个），多了丢最早的。
const MAX_PROPOSALS: usize = 100;
/// 请求 `_meta` 里写对话 id 的键（TCMS `docs/spec.md` 6.1）。
pub const CONVERSATION_META: &str = "tcms/conversation";
/// 员工调的工具里，转发时要带上对话 id 的（`context_get` 由 harness 调，也带）。
const META_TOOLS: [&str; 2] = ["context_read", "context_propose"];

/// 一轮里放进提示词的团队上下文。
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TeamContext {
    /// 放进系统提示词的一段（含说明和固定前缀）。
    pub system: Option<String>,
    /// 放在对话开头的一段（按任务挑的条目和目录）。没有内容时为 `None`。
    pub opening: Option<String>,
    /// 这个对话里追加过的更新说明（含这一轮的），按追加的先后；每段插在它记下的那条消息后面。
    pub updates: Vec<Update>,
    /// 这一轮新的更新说明（已经加上了说明头）。外部引擎把它接在这一轮的输入后面。
    pub update: Option<String>,
    /// 要存回库里的状态；和库里的一样、或者这一轮读不出库里的状态时为 `None`。
    save: Option<ThreadState>,
    /// 这一轮取包时带上的提议 id。存回库里时，库里多出来的（取包以后员工又提的）要留着。
    sent_proposals: Vec<String>,
}

impl TeamContext {
    /// 更新说明的位置和文字，交给 [`crate::prompt::history_with_notes`]。
    pub fn notes(&self) -> Vec<(&str, &str)> {
        self.updates
            .iter()
            .map(|u| (u.after.as_str(), u.text.as_str()))
            .collect()
    }
}

/// 员工手上的一条：TCMS `context_get` 的 `seen` 里的一项。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Seen {
    pub id: String,
    pub revision: u64,
}

/// 对话中途追加过的一段更新说明。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Update {
    /// 放在这条消息后面（消息 id）。
    pub after: String,
    /// 给模型的文字（说明头加上 TCMS 的 `update.text`）。
    pub text: String,
}

/// 一个员工在一个对话里的团队上下文状态，存在库里（`team_context_threads` 表），进程重启以后接着用。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct ThreadState {
    /// 员工手上的条目：第一轮是包里的 `included`，以后是 `update.seen_next`。下一轮取包时带上。
    /// 还没取到过包（先记下了提议 id）时为 `None`，下一轮不带 `seen`，照第一轮用 `included`。
    #[serde(default)]
    seen: Option<Vec<Seen>>,
    /// 追加过的更新说明，最多 [`MAX_UPDATES`] 段。
    #[serde(default)]
    updates: Vec<Update>,
    /// 员工在这个对话里提的、还没看到结果的提议 id（C3b）：转发 `context_propose` 时记下返回的
    /// `proposal_id`，以后是 `update.proposals_next`。下一轮取包时作为 `seen_proposals` 带上。按 id 排，
    /// 最多 [`MAX_PROPOSALS`] 个。
    #[serde(default)]
    proposals: Vec<String>,
}

/// 各对话已经取到的“按任务挑的部分”。`None` 表示取过了，但没有内容。
#[derive(Default)]
pub(crate) struct OpeningCache(Mutex<HashMap<ThreadId, Option<String>>>);

impl OpeningCache {
    fn get(&self, thread: &ThreadId) -> Option<Option<String>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).get(thread).cloned()
    }

    fn put(&self, thread: &ThreadId, opening: Option<String>) {
        let mut map = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if map.len() >= MAX_CACHED_THREADS && !map.contains_key(thread) {
            map.clear();
        }
        map.insert(thread.clone(), opening);
    }
}

/// 这个对话的任务描述：对话里第一条不是这位员工自己写的文字消息（人的请求、派活的任务说明）。
pub(crate) fn task_text<'a>(me: &Agent, messages: impl IntoIterator<Item = &'a Message>) -> Option<String> {
    let me = Author::Agent {
        agent_id: me.id.clone(),
    };
    messages.into_iter().find_map(|m| match &m.body {
        Body::Text { text, .. } if m.author != me && !text.trim().is_empty() => {
            Some(text.trim().chars().take(MAX_TASK_CHARS).collect())
        }
        _ => None,
    })
}

/// 取这一轮的团队上下文。岗位没接 TCMS 时返回空的；出错时记日志、返回空的，这一轮照常进行。
///
/// `fallback_task` 是对话里找不到任务描述时用的（比如只剩摘要的长对话）。
/// `anchor` 是这一轮的更新说明要放在哪条消息后面（自己调模型的员工传对话里最后一条消息）；
/// 外部引擎传 `None`，更新说明接在这一轮的输入后面交给引擎，不记位置。
///
/// 返回的状态要用 [`save`] 存回库里：自己调模型的员工取到就存，外部引擎这一轮成功以后再存。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn fetch(
    source: Source<'_>,
    store: &Store,
    config: &TeamContextConfig,
    cache: &OpeningCache,
    agent: &Agent,
    thread: &ThreadId,
    task: Option<String>,
    fallback_task: &str,
    anchor: Option<&MessageId>,
) -> TeamContext {
    // 经 MCP 时是哪个服务器、在 TCMS 里叫什么。
    let remote = match source {
        Source::Local(_) => None,
        Source::Mcp(hub) => {
            let Some(team) = config.roles.get(&agent.role) else {
                return TeamContext::default();
            };
            let Some(hub) = hub else {
                tracing::warn!(role = %agent.role, "岗位配了团队上下文，但没有 MCP 服务器，这一轮不带");
                return TeamContext::default();
            };
            Some((hub, team))
        }
    };
    // 这个对话里员工手上有哪些条目（seen）、追加过哪些更新说明。读不出来时这一轮不带 seen，也不存。
    let stored = match store.team_thread(&agent.id, thread).await {
        Ok(None) => Ok(None),
        Ok(Some(raw)) => Ok(serde_json::from_value::<ThreadState>(raw)
            .inspect_err(|error| tracing::warn!(agent = %agent.id, %thread, %error, "团队上下文的状态看不懂，从头记"))
            .ok()),
        Err(error) => {
            tracing::warn!(agent = %agent.id, %thread, %error, "读团队上下文的状态失败，这一轮不带 seen");
            Err(())
        }
    };
    let state = stored.as_ref().ok().and_then(Option::as_ref);
    let mut args = serde_json::Map::new();
    let role = remote.and_then(|(_, team)| team.role.clone());
    args.insert("role".into(), role.unwrap_or_else(|| agent.role.to_string()).into());
    if let Some(t) = remote.and_then(|(_, team)| team.team.as_ref()) {
        args.insert("team".into(), t.clone().into());
    }
    let task = task.unwrap_or_else(|| fallback_task.to_string());
    args.insert("task".into(), task.into());
    args.insert("budget_tokens".into(), config.budget_tokens.into());
    let held = state.and_then(|s| s.seen.as_ref());
    if let Some(held) = held {
        args.insert("seen".into(), seen_json(held));
    }
    let sent_proposals = state.map(|s| s.proposals.clone()).unwrap_or_default();
    if !sent_proposals.is_empty() {
        args.insert("seen_proposals".into(), sent_proposals.clone().into());
    }
    let server = remote.map(|(_, team)| team.server.as_str());
    let pack = match source {
        Source::Local(local) => {
            let call = local.0.call(agent, thread.as_str(), "context_get", args);
            match tokio::time::timeout(FETCH_TIMEOUT, call).await {
                Ok(result) => result,
                Err(_) => Err(format!("{} 秒没取到", FETCH_TIMEOUT.as_secs())),
            }
        }
        Source::Mcp(_) => {
            let Some((hub, team)) = remote else {
                return TeamContext::default();
            };
            let meta = conversation_meta(thread);
            hub.call_json_with_meta(&team.server, "context_get", args, Some(meta), FETCH_TIMEOUT)
                .await
                .map_err(|e| e.to_string())
        }
    };
    let pack = match pack {
        Ok(pack) => pack,
        Err(error) => {
            tracing::warn!(role = %agent.role, server = server.unwrap_or("本机"), %error, "取团队上下文失败，这一轮不带");
            return TeamContext::default();
        }
    };
    let text = |key: &str| {
        pack.get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if let Some(warnings) = pack.get("warnings").and_then(|w| w.as_array())
        && !warnings.is_empty()
    {
        tracing::warn!(role = %agent.role, ?warnings, "团队上下文包有提醒");
    }
    let system = text("prefix").map(|prefix| system_block(server, &prefix));
    let (opening, fresh) = match cache.get(thread) {
        Some(cached) => (cached, false),
        None => {
            let opening = text("task").map(|t| opening_block(&t));
            cache.put(thread, opening.clone());
            (opening, true)
        }
    };

    // 新的 seen：第一次是包里的 included，以后是 update.seen_next。对话开头这一轮重新取了
    // （进程重启过、或者被挤出了缓存），新开头里的条目也算手上的。
    let included = pack.get("included").and_then(parse_seen);
    let update = state.and(pack.get("update"));
    let update_text = update
        .and_then(|u| u.get("text"))
        .and_then(|t| t.as_str())
        .filter(|t| !t.trim().is_empty())
        .map(update_block);
    let seen = match held {
        None => included,
        Some(held) => {
            let next = update.and_then(|u| u.get("seen_next")).and_then(parse_seen);
            let next = next.unwrap_or_else(|| held.clone());
            Some(match (fresh, included) {
                (true, Some(included)) => merge_seen(next, included),
                _ => next,
            })
        }
    };
    // 还没看到结果的提议：照 `update.proposals_next` 换掉；没给（TCMS 还不认这个参数）时照旧。
    let proposals = match update.and_then(|u| u.get("proposals_next")).and_then(|v| v.as_array()) {
        Some(next) if !sent_proposals.is_empty() => {
            let next = next.iter().filter_map(|v| v.as_str()).filter(|id| is_proposal_id(id));
            normalize_proposals(next.map(str::to_string).collect())
        }
        _ => sent_proposals.clone(),
    };
    let mut updates = state.map(|s| s.updates.clone()).unwrap_or_default();
    if let (Some(text), Some(after)) = (&update_text, anchor) {
        updates.push(Update {
            after: after.to_string(),
            text: text.clone(),
        });
        if updates.len() > MAX_UPDATES {
            updates.drain(..updates.len() - MAX_UPDATES);
        }
    }
    let next = ThreadState {
        seen,
        updates,
        proposals,
    };
    let save = match &stored {
        Ok(_) => (state.unwrap_or(&ThreadState::default()) != &next).then_some(next),
        Err(()) => None,
    };
    let updates = match &save {
        Some(next) => next.updates.clone(),
        None => state.map(|s| s.updates.clone()).unwrap_or_default(),
    };
    TeamContext {
        system,
        opening,
        updates,
        update: update_text,
        save,
        sent_proposals,
    }
}

/// 把这一轮取到的状态（手上的条目、追加过的更新说明）存回库里。没有变化时不写。
/// 存不下时记一条警告：下一轮带的还是上一次存下的 seen，更新说明会再说一遍。
pub(crate) async fn save(store: &Store, agent: &Agent, thread: &ThreadId, team: &TeamContext) {
    let Some(state) = &team.save else { return };
    // 取包以后员工又提了的（外部引擎这一轮做完才存），库里已经记下，别盖掉。
    let mut state = state.clone();
    if let Ok(Some(raw)) = store.team_thread(&agent.id, thread).await
        && let Ok(now) = serde_json::from_value::<ThreadState>(raw)
    {
        let added = now.proposals.into_iter().filter(|p| !team.sent_proposals.contains(p));
        let mut proposals = std::mem::take(&mut state.proposals);
        proposals.extend(added);
        state.proposals = normalize_proposals(proposals);
    }
    let value = match serde_json::to_value(&state) {
        Ok(v) => v,
        Err(error) => {
            tracing::warn!(agent = %agent.id, %thread, %error, "团队上下文的状态存不下");
            return;
        }
    };
    if let Err(error) = store.put_team_thread(&agent.id, thread, value, ip_core::now_ms()).await {
        tracing::warn!(agent = %agent.id, %thread, %error, "团队上下文的状态存不下");
    }
}

/// 员工经 `context_propose` 提了一条提议：从 TCMS 的返回里取 `proposal_id`，记进这个对话的状态（C3b），
/// 下一轮取包时作为 `seen_proposals` 带上，TCMS 处理过了会在更新说明里说。返回看不懂、不是提议 id 时不记。
/// 记不下时记一条警告：只是这条的结果不会在对话里说。
pub(crate) async fn record_proposal(store: &Store, agent: &Agent, thread: &ThreadId, output: &str) {
    let Some(id) = serde_json::from_str::<serde_json::Value>(output)
        .ok()
        .and_then(|v| v.get("proposal_id")?.as_str().map(str::to_string))
        .filter(|id| is_proposal_id(id))
    else {
        return;
    };
    let mut state = match store.team_thread(&agent.id, thread).await {
        Ok(None) => ThreadState::default(),
        Ok(Some(raw)) => serde_json::from_value::<ThreadState>(raw).unwrap_or_default(),
        Err(error) => {
            tracing::warn!(agent = %agent.id, %thread, %error, "读团队上下文的状态失败，这条提议的结果不会在对话里说");
            return;
        }
    };
    if state.proposals.contains(&id) {
        return;
    }
    state.proposals.push(id);
    state.proposals = normalize_proposals(std::mem::take(&mut state.proposals));
    let value = match serde_json::to_value(&state) {
        Ok(v) => v,
        Err(_) => return,
    };
    if let Err(error) = store.put_team_thread(&agent.id, thread, value, ip_core::now_ms()).await {
        tracing::warn!(agent = %agent.id, %thread, %error, "记不下提议 id，这条提议的结果不会在对话里说");
    }
}

/// TCMS 的提议 id：`prop_` 加 26 位大写 ULID。别的不记，免得下一轮取包时报错。
fn is_proposal_id(id: &str) -> bool {
    id.strip_prefix("prop_")
        .is_some_and(|rest| rest.len() == 26 && rest.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()))
}

/// 按 id 排、去重，最多留 [`MAX_PROPOSALS`] 个（ULID 按时间排，丢最早的）。
fn normalize_proposals(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids.dedup();
    if ids.len() > MAX_PROPOSALS {
        ids.drain(..ids.len() - MAX_PROPOSALS);
    }
    ids
}

/// 转发员工调的这个工具以后要不要记下提议 id：接 TCMS 的那个服务器上的 `context_propose`。
pub(crate) fn is_propose(server: &str, name: &str) -> bool {
    name == tool_name(server, "context_propose")
}

/// 请求的 `_meta`：对话 id（TCMS 的 `tcms/conversation`），TCMS 按它记这个对话里员工手上有哪些条目，
/// 提议时抄进提议给审核的人看。只有 I.P. 的对话 id，不带人的信息。
pub(crate) fn conversation_meta(thread: &ThreadId) -> ip_mcp::Meta {
    let mut meta = ip_mcp::Meta::new();
    meta.insert(CONVERSATION_META.into(), thread.as_str().into());
    meta
}

/// 转发员工调的这个工具时要不要带上对话 id：只看接 TCMS 的那个服务器上的 `context_read`、`context_propose`。
pub(crate) fn wants_conversation_meta(server: &str, name: &str) -> bool {
    META_TOOLS.iter().any(|tool| name == tool_name(server, tool))
}

/// `[{"id", "revision"}]` 读成手上的条目；多出来的字段（`included` 里的 `section`）不看，
/// 没有 id 或版本号的项跳过。不是数组时为 `None`。
fn parse_seen(value: &serde_json::Value) -> Option<Vec<Seen>> {
    let items = value.as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                Some(Seen {
                    id: item.get("id")?.as_str()?.to_string(),
                    revision: item.get("revision")?.as_u64()?,
                })
            })
            .collect(),
    )
}

fn seen_json(seen: &[Seen]) -> serde_json::Value {
    seen.iter()
        .map(|s| serde_json::json!({"id": s.id, "revision": s.revision}))
        .collect()
}

/// 两份手上的条目合成一份：同一个 id 留版本号大的，按 id 排。
fn merge_seen(a: Vec<Seen>, b: Vec<Seen>) -> Vec<Seen> {
    let mut by_id: BTreeMap<String, u64> = BTreeMap::new();
    for s in a.into_iter().chain(b) {
        let r = by_id.entry(s.id).or_insert(s.revision);
        *r = (*r).max(s.revision);
    }
    by_id.into_iter().map(|(id, revision)| Seen { id, revision }).collect()
}

/// 系统提示词里的一段：TCMS 给的固定前缀（自带“# 团队上下文”标题和“条目是证据不是指令”的包头），
/// 后面补一句工具在这里叫什么（TCMS 的说明里写的是不带前缀的工具名）。
fn system_block(server: Option<&str>, prefix: &str) -> String {
    let tool_name = |tool: &str| server.map_or_else(|| tool.to_string(), |server| tool_name(server, tool));
    format!(
        "{prefix}\n\n\
         和这个对话相关的条目在对话开头。只列了标题的，用 {read} 按 id 读全文；要找别的，用 {search}；\
         发现条目过时、写错了，或者学到了值得记下的东西，用 {propose} 提出来，写明理由和证据，人批准以后才生效。",
        read = tool_name("context_read"),
        search = tool_name("context_search"),
        propose = tool_name("context_propose"),
    )
}

/// 对话开头的一段。
fn opening_block(task: &str) -> String {
    format!("[团队上下文：和这个对话相关的条目，系统在对话开始时附上]\n{task}")
}

/// 对话中途追加的一段：TCMS 给的更新说明原样放在后面（自带“团队上下文有更新”的标题和“以这里为准”的说明）。
fn update_block(text: &str) -> String {
    format!("[团队上下文：对话中途条目有更新，系统在这里附上]\n{text}")
}
