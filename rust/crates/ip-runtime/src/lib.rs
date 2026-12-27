//! 数字员工运行时：每个数字员工是一个 tokio 任务，不是一个 CLI 进程。
//!
//! 一轮工作：从存储读对话历史 → 拼提示词 → 流式调模型 → 执行工具 → 把每一步写回存储，
//! 直到模型不再调用工具或达到步数上限。过程中的事件（流式文字、新消息、结束）广播给订阅者，
//! WebSocket 服务就是订阅者之一。
//!
//! 空闲的数字员工只占一个挂起的任务和一个通道，几百个员工常驻一台机器没有压力。

pub mod action_approval;
#[cfg(test)]
mod action_approval_tests;
mod agent;
#[cfg(test)]
mod agent_view_tests;
pub mod attachment_files;
#[cfg(test)]
mod attachment_tests;
mod budget;
mod budget_cap;
#[cfg(test)]
mod budget_cap_tests;
pub mod engine;
pub mod gate;
#[cfg(test)]
mod gate_tests;
mod gateway;
mod handoff;
#[cfg(test)]
mod handoff_tests;
pub mod memory;
mod memory_tools;
#[cfg(test)]
mod notice_tests;
mod notices;
mod plan_tools;
pub mod progress;
mod prompt;
mod shell_guard;
#[cfg(test)]
mod shell_guard_tests;
#[cfg(test)]
mod stream_retry_tests;
#[cfg(test)]
mod sub_agent_tests;
pub mod sub_agents;
pub mod team;
#[cfg(test)]
mod team_tests;
#[cfg(test)]
mod temp_sub_agent_tests;
#[cfg(test)]
mod tests;
mod work;
mod work_tools;
#[cfg(test)]
mod workspace_attachment_tests;

pub use budget::{KEEP_ESCALATE_IMPORTANCE, TIGHT_SHARE};
pub use gate::{ContentionEntry, ContentionKind, QueueDisposition, ResourceContention, RoleBudget};
pub use gateway::TURN_TOKEN_GRACE;
pub use shell_guard::high_risk;
pub use work::{NewTask, TaskUpdate};

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock, Weak};

use ip_core::{
    Agent, AgentId, AgentImportance, Approval, ApprovalSubject, Author, Message, Notice, OrbitPin, Role, RoleId, Task,
    TaskId, ThreadId,
};
use ip_models::{ModelRegistry, Usage};
use ip_store::Store;
use ip_tools::Toolbox;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;

/// 运行时参数。
#[derive(Clone, Debug)]
pub struct RuntimeConfig {
    /// 所有岗位共用的组织规则，放在系统提示词最前面，让不同岗位的请求也能共享前缀缓存。
    pub org_prompt: String,
    /// 一轮里最多调用模型几次（每次可能带若干工具调用）。
    pub max_steps: u32,
    /// 每轮读入的最近消息数。
    pub history_limit: usize,
    /// 发给模型的上下文超过这么多字时，把较早的对话压缩成摘要。0 表示不压缩。
    pub context_budget_chars: usize,
    /// 岗位记忆：开关和各层的大小上限。
    pub memory: memory::MemoryConfig,
    /// 接团队上下文系统的岗位（`docs/ip/team-context.md`）。
    pub team_context: team::TeamContextConfig,
    /// 编在同一个进程里的团队上下文（桌面版，`docs/ip/desktop.md` 8.2）。有它时每个岗位都接，不看 `team_context.roles`。
    pub team_local: Option<team::LocalTeam>,
    /// 任务最多能委派几层（员工在执行对话里继续往下派活时加一层）。
    pub max_delegation_depth: u32,
    /// 每个员工收件箱的容量；满了以后 `send` 会等待。
    pub inbox_capacity: usize,
    /// 事件广播的缓冲；订阅者跟不上时会丢最旧的事件（收到 `Lagged`）。
    pub event_capacity: usize,
    /// 员工看到的消息时间按哪个时区显示，相对 UTC 的分钟数（北京时间是 480）。默认 0，即 UTC。
    pub utc_offset_minutes: i64,
    /// 哪些岗位的哪些操作要先问人（D-67）。
    pub action_approvals: action_approval::ActionApprovalConfig,
    /// 桌面版的硬规则（`docs/ip/desktop.md` 6.2）：没有隔离时每条 `shell` 命令都先问人，有隔离时高危的先问。
    /// 对所有岗位生效，和 `action_approvals` 写了什么无关；只能由程序打开，配置文件里没有这一项。
    pub shell_guard: bool,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            org_prompt: String::new(),
            max_steps: 24,
            history_limit: 200,
            context_budget_chars: 60_000,
            memory: memory::MemoryConfig::default(),
            team_context: team::TeamContextConfig::default(),
            team_local: None,
            max_delegation_depth: 3,
            inbox_capacity: 64,
            event_capacity: 4096,
            utc_offset_minutes: 0,
            action_approvals: action_approval::ActionApprovalConfig::default(),
            shell_guard: false,
        }
    }
}

/// 广播给订阅者的事件。按 `type` 字段区分，直接序列化给前端。
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum RuntimeEvent {
    TurnStarted {
        agent_id: AgentId,
        thread_id: ThreadId,
    },
    /// 模型刚生成的一段文字。完整文字随后以 `Message` 事件给出。
    Delta {
        agent_id: AgentId,
        thread_id: ThreadId,
        text: String,
    },
    /// 一条消息已经写入存储。
    Message {
        message: Message,
    },
    TurnFinished {
        agent_id: AgentId,
        thread_id: ThreadId,
        steps: u32,
        usage: Usage,
        /// 这一轮按配置价格折算的美元费用；模型没配价格时为 0。
        cost_usd: f64,
        /// 从开始处理到结束，不含在收件箱里排队的时间。
        #[ts(type = "number")]
        elapsed_ms: u64,
    },
    TurnFailed {
        agent_id: AgentId,
        thread_id: ThreadId,
        error: String,
    },
    /// 人叫停了这一轮（D-49）：模型流断开、外部引擎整组进程终止、还没开始的排队工作清掉。
    /// 叫停的这一轮不发 `TurnFinished`、`TurnFailed`。
    TurnCancelled {
        agent_id: AgentId,
        thread_id: ThreadId,
        /// 谁叫停的。
        by: String,
        /// 一起清掉的、还没开始的对话。
        dropped: Vec<ThreadId>,
        /// 是暂停（D-57）停下的：这一轮留着，恢复后接着做，排着的也没清。叫停时不出现。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(optional, as = "Option<bool>")]
        paused: bool,
    },
    /// 员工被暂停或恢复了（D-57）：`paused_by` 是谁暂停的，恢复时为空。暂停只在内存里，重启后都恢复正常。
    AgentPauseChanged {
        agent_id: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        paused_by: Option<String>,
    },
    /// 任务新建或变更。
    TaskChanged {
        task: Task,
    },
    /// 审批卡片新建或被选定。
    ApprovalChanged {
        approval: Approval,
    },
    /// 星图上人固定的轨道改了（`docs/ip/m2-spec.md` D-40）。`pins` 是改完后的整张表，各端直接换上。
    OrbitPinsChanged {
        pins: Vec<OrbitPin>,
    },
    /// 组织在线改了：新建了岗位，新建、改了或删了员工（D-42）。带上改完后的全部岗位和员工，各端直接换上。
    OrgChanged {
        roles: Vec<Role>,
        agents: Vec<Agent>,
    },
    /// 人在星图上调的重要度改了（D-47）。`importance` 是改完后的整张表，各端直接换上。
    AgentImportanceChanged {
        importance: Vec<AgentImportance>,
    },
    /// 模型端点满了，员工在排队；排队的人有变化时推一次，排完了再推一次空的 `queue`（D-47）。
    ResourceContention {
        contention: ResourceContention,
    },
    /// 今天的模型费用变了（D-52）：每一轮结束（在 `turn_finished` / `turn_failed` 之前）、每次语义分派之后推，
    /// 带上和 `spend_today` 一样的整张表。
    SpendChanged {
        spend: SpendToday,
    },
    /// 一位员工的报告列表变了（D-52）：他的一轮结束后，`reports/` 下有新的或改过、删掉的报告时推。
    /// `reports` 是这位员工现在的全部报告，新改的在前，和 `list_reports { agent_id }` 一样。
    ReportsChanged {
        agent_id: AgentId,
        reports: Vec<ReportInfo>,
    },
    /// 定时任务新建、改了、启停、删了，或者跑了一次（D-52）。不带内容：定时任务表只给“管理”权限看，
    /// 收到的设备有权限就自己重拉 `list_schedules`。
    SchedulesChanged,
    /// 管理设备删掉了一个附件（D-61）：各端把引用它的消息里的附件显示成“已删除”，丢掉取过的内容。
    AttachmentDeleted {
        attachment_id: ip_core::AttachmentId,
    },
}

/// 员工写的一份报告（`list_reports` 的一项，`reports_changed` 事件里也有）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ReportInfo {
    pub agent_id: AgentId,
    /// 相对员工工作目录的路径，形如 `reports/2026-11-16-cpi.md`。
    pub path: String,
    #[ts(type = "number")]
    pub bytes: u64,
    #[ts(type = "number")]
    pub modified_ms: i64,
}

/// [`Runtime::memory_lock`] 拿到的两把锁，放掉时一起放。
pub struct MemoryLock<'a> {
    _pass: tokio::sync::MutexGuard<'a, ()>,
    _write: tokio::sync::MutexGuard<'a, ()>,
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("数字员工 {0} 已存在")]
    DuplicateAgent(AgentId),
    #[error("找不到数字员工 {0}")]
    UnknownAgent(AgentId),
    #[error("数字员工 {0} 的岗位是 {1}，但传入的岗位是 {2}")]
    RoleMismatch(AgentId, String, String),
    #[error("数字员工 {0} 已停止")]
    AgentStopped(AgentId),
    #[error("数字员工 {0} 正在处理工作，等这一轮做完再改")]
    AgentBusy(AgentId),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Store(#[from] ip_store::StoreError),
}

/// 一次叫停请求（D-49）。`generation` 每次加一，员工按它分辨是不是新的请求。
#[derive(Clone, Debug)]
pub(crate) struct StopRequest {
    pub generation: u64,
    pub by: String,
}

/// 叫停时员工手上的工作（D-49）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct StopOutcome {
    /// 正在做的那一轮的对话；空闲时为空。
    pub running: Option<ThreadId>,
    /// 排着、还没开始的对话。
    pub queued: Vec<ThreadId>,
    /// 级联（D-57）时一起叫停或暂停的麾下小兵。没有时不出现。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<AgentId>>")]
    pub sub_agents: Vec<AgentId>,
}

/// 一位员工暂停没有（D-57）。
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PauseState {
    pub agent_id: AgentId,
    /// 谁暂停的；没暂停时为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paused_by: Option<String>,
}

/// 创建一个数字员工所需的全部信息。
pub struct AgentSetup {
    pub agent: Agent,
    pub role: Role,
    /// 没有工具箱的员工没有工作目录（仍有组织工具和 MCP 工具）。
    pub toolbox: Option<Toolbox>,
    /// 组织配置的 MCP 服务器；按岗位过滤后给员工用。
    pub mcp: Option<Arc<ip_mcp::McpHub>>,
    /// 组织配置的数据源（`data_catalog`、`data_series`）；按岗位过滤。
    pub data: Option<Arc<ip_data::DataHub>>,
    /// 把每一轮交给外部引擎（如 Codex）；`None` 时用内置循环。
    pub engine: Option<Arc<dyn engine::Engine>>,
}

type AgentTable = RwLock<HashMap<AgentId, AgentEntry>>;

/// 员工任务共享的部分。员工表只持弱引用：收件箱归运行时所有，员工任务不会让自己的收件箱一直不关。
pub(crate) struct Shared {
    pub store: Store,
    pub models: ModelRegistry,
    pub events: broadcast::Sender<RuntimeEvent>,
    pub config: RuntimeConfig,
    pub directory: RwLock<work::Directory>,
    /// 岗位每日模型费用。
    pub ledger: budget::Ledger,
    /// 同一时间只跑一轮记忆提炼。
    pub memory_pass: tokio::sync::Mutex<()>,
    /// 写更正和人关掉、清空记忆用的轻量锁（#111 第 2 条）。拿着它时不调模型，只做几次存储读写。
    /// 要两把锁时先拿 `memory_pass` 再拿它（见 [`Runtime::memory_lock`]），员工记更正只拿它，
    /// 所以记一条更正不用等正在跑的合并。只管住同一个进程里的写入。
    pub memory_write: tokio::sync::Mutex<()>,
    /// 已经处理完的对话和当时它最后一条消息的时间。没有新消息的对话下一轮直接跳过，不用再读一遍。
    /// 只在内存里，重启后重新看一遍；每轮只留这一轮扫到的对话，不会一直涨。
    pub memory_seen: std::sync::Mutex<HashMap<ThreadId, i64>>,
    /// 外部引擎的本轮令牌。
    pub grants: gateway::Grants,
    /// 各对话开头的团队上下文（按任务挑的部分），取到一次就不再换。
    pub team_openings: team::OpeningCache,
    /// `/mcp` 的地址；服务开始监听后才有。
    pub mcp_url: RwLock<Option<String>>,
    /// 谁在跑哪一轮、谁的收件箱里排着哪些对话（估进度用，`docs/ip/progress-design.md`）。
    pub live: progress::Live,
    /// 各岗位的历史基线和算好的时刻，[`progress::BASELINE_TTL_MS`] 内复用。
    pub baselines: std::sync::Mutex<HashMap<RoleId, (i64, Arc<progress::RoleHistory>)>>,
    /// 人在星图上调的重要度（D-47）。
    pub importance: Arc<gate::Importance>,
    /// 各模型端点满了时的队伍（D-47）。
    pub gates: gate::Gates,
    /// 今天预算用满了的岗位（D-55），`budget_cap.rs`。
    pub(crate) budget_caps: budget_cap::BudgetCaps,
    /// 限流、预算紧张退回默认模型的提示（D-62）。
    pub(crate) notices: notices::Notices,
    /// 建、删临时小兵的一方（D-59）；不是按 ip.yaml 启动的主机没有。
    pub(crate) sub_agent_host: RwLock<Option<Arc<dyn sub_agents::SubAgentHost>>>,
    /// 正在等人批准的高危操作（D-67）。
    pub(crate) action_waiters: action_approval::Waiters,
    agents: Weak<AgentTable>,
}

impl Shared {
    /// 今天（UTC）各岗位和语义分派已花的模型费用。账本在内存里，取一次不查库（换日后第一次除外）。
    pub async fn spend_today(&self) -> Result<SpendToday, RuntimeError> {
        let budget::Today {
            date,
            mut spent,
            mut tokens,
            agents,
        } = self.ledger.today(&self.store).await?;
        let routing = RoleId::from(budget::ROUTING);
        let routing_usd = spent.remove(&routing).unwrap_or(0.0);
        let routing_tokens = tokens.remove(&routing).unwrap_or_default();
        Ok(SpendToday {
            date,
            roles: spent.into_iter().collect(),
            routing_usd,
            tokens: tokens.into_iter().collect(),
            routing_tokens,
            by_agent: agents.into_iter().collect(),
        })
    }

    /// 推一次今天的费用（D-52）。取不到时只记日志，客户端照旧可以拉 `spend_today`。
    pub async fn publish_spend(&self) {
        match self.spend_today().await {
            Ok(spend) => self.emit(RuntimeEvent::SpendChanged { spend }),
            Err(e) => tracing::warn!(error = %e, "今天的费用没取到，这次不推"),
        }
    }

    pub fn emit(&self, event: RuntimeEvent) {
        // 没有订阅者时 send 返回错误，属于正常情况。
        let _ = self.events.send(event);
    }

    /// 只把消息写进对话，不通知任何员工。
    pub async fn post(&self, message: Message) -> Result<Message, RuntimeError> {
        self.store.append_message(message.clone()).await?;
        self.emit(RuntimeEvent::Message {
            message: message.clone(),
        });
        Ok(message)
    }

    /// 通知员工处理某个对话（对话里的新消息已经写好）。
    pub async fn dispatch(&self, to: &AgentId, thread_id: ThreadId, escalate: bool) -> Result<(), RuntimeError> {
        let (inbox, pending) = {
            let table = self
                .agents
                .upgrade()
                .ok_or_else(|| RuntimeError::AgentStopped(to.clone()))?;
            let agents = table.read().unwrap_or_else(|p| p.into_inner());
            agents
                .get(to)
                .map(|e| (e.inbox.clone(), e.pending.clone()))
                .ok_or_else(|| RuntimeError::UnknownAgent(to.clone()))?
        };
        pending.fetch_add(1, Ordering::Relaxed);
        // 先记“在排队”再送进去：员工可能马上就开始，开始时会把它撤掉。
        self.live.queue(to, &thread_id);
        if inbox
            .send(Work {
                thread: thread_id.clone(),
                escalate,
            })
            .await
            .is_err()
        {
            pending.fetch_sub(1, Ordering::Relaxed);
            self.live.unqueue(to, &thread_id);
            return Err(RuntimeError::AgentStopped(to.clone()));
        }
        Ok(())
    }
}

/// 交给员工的一件工作：处理某个对话。
pub(crate) struct Work {
    pub thread: ThreadId,
    /// 这一轮用岗位的升级模型。
    pub escalate: bool,
}

struct AgentEntry {
    /// 带着只读的 `tools_enabled`、`engine_kind`（D-53）；`mcp_servers` 列的时候现填，见 [`AgentEntry::listed`]。
    agent: Agent,
    /// 组织配置的 MCP 服务器，列员工时用来填他的岗位能用哪些。
    mcp: Option<Arc<ip_mcp::McpHub>>,
    inbox: mpsc::Sender<Work>,
    /// 叫停（D-49）：发一个新的叫停请求，员工马上停掉手上这一轮、清掉排着的。
    stop: tokio::sync::watch::Sender<Option<StopRequest>>,
    /// 暂停（D-57）：有值时员工停下手上这一轮、不开始新的，来的工作排着；值是谁暂停的。只在内存里。
    paused: tokio::sync::watch::Sender<Option<String>>,
    /// 已送达但还没处理完的工作数，用来挑最空闲的员工。
    pending: Arc<AtomicUsize>,
    /// 经 MCP 服务端开放给外部引擎的工具。
    tools: gateway::OrgTools,
    /// 工作目录（有工具箱的员工才有）：删附件时去这里删放进去的副本（D-61）。
    workspace: Option<std::path::PathBuf>,
    task: JoinHandle<()>,
}

impl AgentEntry {
    /// 列给客户端的样子：MCP 服务器名现填（后台重连可能刚接上一个）。
    fn listed(&self) -> Agent {
        let mut agent = self.agent.clone();
        agent.mcp_servers = self
            .mcp
            .as_ref()
            .map(|hub| hub.servers_for(&agent.role))
            .unwrap_or_default();
        agent
    }
}

/// 今天（UTC 自然日）的模型费用。
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct SpendToday {
    /// `YYYY-MM-DD`。
    pub date: String,
    /// 岗位 id → 美元。今天还没花钱的岗位不列出。
    pub roles: std::collections::BTreeMap<RoleId, f64>,
    /// 语义分派调用模型花的美元，不占岗位预算。
    pub routing_usd: f64,
    /// 岗位 id → 今天的 token 用量，每轮结束时累计。提示词缓存命中率 = `cached_tokens / prompt_tokens`
    /// （`prompt_tokens` 已包含命中缓存的部分）。今天还没调过模型的岗位不列出。
    pub tokens: std::collections::BTreeMap<RoleId, Usage>,
    /// 语义分派的 token 用量。
    pub routing_tokens: Usage,
    /// 员工 id（含小兵）→ 今天的费用和 token（D-53），每一轮做完或失败时累计。岗位记忆的提炼、叫停的一轮
    /// 停之前花的只记在岗位上，所以一个岗位的员工加起来可能比 `roles` 里的少。今天还没干过活的员工不列出；
    /// 一个都没有时不带（旧主机也不带）。
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(as = "Option<std::collections::BTreeMap<AgentId, AgentSpend>>", optional)]
    pub by_agent: std::collections::BTreeMap<AgentId, AgentSpend>,
}

/// 一位员工今天的费用和 token（D-53）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct AgentSpend {
    /// 美元；没登记价格的模型不计。
    pub usd: f64,
    pub tokens: Usage,
}

/// 运行时句柄，克隆开销很小。
#[derive(Clone)]
pub struct Runtime {
    shared: Arc<Shared>,
    agents: Arc<AgentTable>,
}

impl Runtime {
    pub fn new(store: Store, models: ModelRegistry, config: RuntimeConfig) -> Self {
        let (events, _) = broadcast::channel(config.event_capacity.max(1));
        let agents = Arc::new(RwLock::new(HashMap::new()));
        let importance = Arc::new(gate::Importance::default());
        let gates = gate::Gates::new(Arc::clone(&importance), events.clone());
        Self {
            shared: Arc::new(Shared {
                store,
                models,
                events,
                config,
                directory: RwLock::default(),
                ledger: budget::Ledger::default(),
                memory_pass: tokio::sync::Mutex::new(()),
                memory_write: tokio::sync::Mutex::new(()),
                memory_seen: std::sync::Mutex::default(),
                grants: gateway::Grants::default(),
                team_openings: team::OpeningCache::default(),
                mcp_url: RwLock::default(),
                live: progress::Live::default(),
                baselines: std::sync::Mutex::default(),
                importance,
                gates,
                budget_caps: budget_cap::BudgetCaps::default(),
                action_waiters: action_approval::Waiters::default(),
                notices: notices::Notices::default(),
                sub_agent_host: RwLock::default(),
                agents: Arc::downgrade(&agents),
            }),
            agents,
        }
    }

    pub fn store(&self) -> &Store {
        &self.shared.store
    }

    /// 跑一轮记忆提炼：从闲置够久的对话里按岗位提炼摘要。没开记忆时什么都不做。
    /// `now_ms` 由调用方给，测试里可以拨快时间。
    pub async fn memory_pass(&self, now_ms: i64) -> Result<memory::extract::PassReport, RuntimeError> {
        memory::extract::run_pass(&self.shared, now_ms).await
    }

    /// 人在控制台改记忆时拿的锁：先拿提炼和合并用的那把，免得正在跑的一轮合并把刚删掉的内容又写回去；
    /// 再拿写更正用的那把，员工记更正的“查开关、查数量、写入”就不会和关掉、清空交错（#111 第 2 条）。
    pub async fn memory_lock(&self) -> MemoryLock<'_> {
        let pass = self.shared.memory_pass.lock().await;
        let write = self.shared.memory_write.lock().await;
        MemoryLock {
            _pass: pass,
            _write: write,
        }
    }

    /// 这个岗位开没开记忆。
    pub fn memory_enabled_for(&self, role: &RoleId) -> bool {
        self.shared.config.memory.enabled_for(role)
    }

    /// 跑一轮岗位记忆合并：选中的对话摘要有变化的岗位，各合并出新的一版记忆摘要。
    pub async fn memory_consolidate(
        &self,
        now_ms: i64,
    ) -> Result<memory::consolidate::ConsolidateReport, RuntimeError> {
        memory::consolidate::run_pass(&self.shared, now_ms).await
    }

    /// 跑一轮“把岗位记忆提给团队上下文”：接了 TCMS、开了 `share_memory` 的岗位，岗位记忆摘要有新的一版时，
    /// 挑出对整个团队都成立的几条，用 `context_propose` 提到团队范围。`hub` 是接 TCMS 的 MCP 服务器。
    pub async fn memory_share(
        &self,
        hub: Option<&ip_mcp::McpHub>,
        now_ms: i64,
    ) -> Result<memory::share::ShareReport, RuntimeError> {
        memory::share::run_pass(&self.shared, hub, now_ms).await
    }

    /// 后台多久跑一轮记忆提炼；没开记忆时是 `None`。
    pub fn memory_interval(&self) -> Option<std::time::Duration> {
        let memory = &self.shared.config.memory;
        memory
            .enabled
            .then(|| std::time::Duration::from_secs(memory.interval_minutes.max(1).saturating_mul(60)))
    }

    /// 今天（UTC）各岗位和语义分派已花的模型费用。
    pub async fn spend_today(&self) -> Result<SpendToday, RuntimeError> {
        self.shared.spend_today().await
    }

    /// 服务端语义分派调用了一次模型：按价格记到“自动分派”名下，返回这次的美元数。
    /// 模型没登记价格时不计费，返回 0；token 用量照记。
    pub async fn charge_routing(&self, model: &str, usage: &Usage) -> Result<f64, RuntimeError> {
        let routing = RoleId::from(budget::ROUTING);
        self.shared
            .ledger
            .record_tokens(&self.shared.store, &routing, *usage)
            .await?;
        let usd = match self.shared.models.price(model) {
            Some(price) => price.cost(usage),
            None => 0.0,
        };
        self.shared.ledger.charge(&self.shared.store, &routing, usd).await?;
        if *usage != Usage::default() || usd > 0.0 {
            self.shared.publish_spend().await;
        }
        Ok(usd)
    }

    /// 配置的模型端点（服务端做语义路由时用）。
    pub fn models(&self) -> &ModelRegistry {
        &self.shared.models
    }

    pub fn subscribe(&self) -> broadcast::Receiver<RuntimeEvent> {
        self.shared.events.subscribe()
    }

    /// 换上人在星图上调的重要度（D-47），没调过的员工不在表里。正在排队的端点按新顺序再推一次。
    pub fn set_importance(&self, importance: HashMap<AgentId, f64>) {
        self.shared.importance.replace(importance);
        self.shared.gates.republish();
        self.shared.republish_budget_caps();
    }

    /// 现在的资源争用：有人在排队的模型端点（D-47），今天预算用满了的岗位（D-55），
    /// 限流了的端点和预算紧张退回默认模型的岗位（D-62）。
    pub fn contention(&self) -> Vec<ResourceContention> {
        let mut all = self.shared.gates.contended();
        all.extend(self.shared.budget_contention());
        all.extend(self.shared.notice_contention());
        all
    }

    /// 启动一个数字员工。
    pub fn spawn_agent(&self, setup: AgentSetup) -> Result<(), RuntimeError> {
        if setup.agent.role != setup.role.id {
            return Err(RuntimeError::RoleMismatch(
                setup.agent.id.clone(),
                setup.agent.role.to_string(),
                setup.role.id.to_string(),
            ));
        }
        let mut agents = self.agents.write().unwrap_or_else(|p| p.into_inner());
        if agents.contains_key(&setup.agent.id) {
            return Err(RuntimeError::DuplicateAgent(setup.agent.id));
        }
        let (inbox, rx) = mpsc::channel(self.shared.config.inbox_capacity.max(1));
        let (stop, stop_rx) = tokio::sync::watch::channel(None);
        let (paused, paused_rx) = tokio::sync::watch::channel(None);
        let agent = setup.agent.clone();
        // 列员工时带上的只读能力（D-53）：按他实际拿到的填，不信配置里写的。
        let mut listed = agent.clone();
        listed.tools_enabled = setup.toolbox.is_some();
        listed.engine_kind = setup.engine.as_ref().map(|e| e.kind().to_string());
        let mcp = setup.mcp.clone();
        {
            let mut dir = self.shared.directory.write().unwrap_or_else(|p| p.into_inner());
            dir.roles
                .entry(setup.role.id.clone())
                .or_insert_with(|| setup.role.clone());
            dir.agents.insert(agent.id.clone(), agent.clone());
        }
        let pending = Arc::new(AtomicUsize::new(0));
        let tools = gateway::OrgTools::new(&self.shared.config, &setup);
        let workspace = setup.toolbox.as_ref().map(|t| t.workspace().to_path_buf());
        let worker = agent::Worker::new(self.shared.clone(), setup, pending.clone());
        let task = tokio::spawn(worker.run(rx, stop_rx, paused_rx));
        agents.insert(
            agent.id.clone(),
            AgentEntry {
                agent: listed,
                mcp,
                inbox,
                stop,
                paused,
                pending,
                tools,
                workspace,
                task,
            },
        );
        Ok(())
    }

    /// 叫停员工手上的工作（D-49）：正在做的这一轮马上停（模型流断开、外部引擎整组进程终止、
    /// 进行中的工具调用丢弃），收件箱里还没开始的也清掉。员工不停止，之后来的消息照常处理。
    /// 手上没有工作时什么都不做。返回叫停时在做和排着的对话。
    pub fn stop_agent(&self, id: &AgentId, by: impl Into<String>) -> Result<StopOutcome, RuntimeError> {
        self.stop_agent_with(id, by, false)
    }

    /// [`Runtime::stop_agent`]，`cascade` 时麾下小兵一起叫停（D-57），叫停了哪些写在 `sub_agents` 里（手上没活的也算）。
    pub fn stop_agent_with(
        &self,
        id: &AgentId,
        by: impl Into<String>,
        cascade: bool,
    ) -> Result<StopOutcome, RuntimeError> {
        let by = by.into();
        let agents = self.agents.read().unwrap_or_else(|p| p.into_inner());
        let entry = agents.get(id).ok_or_else(|| RuntimeError::UnknownAgent(id.clone()))?;
        let live = self.shared.live.snapshot();
        let stop_one = |id: &AgentId, entry: &AgentEntry| {
            let outcome = StopOutcome {
                running: live.running.get(id).map(|r| r.thread_id.clone()),
                queued: live.queued.get(id).cloned().unwrap_or_default(),
                sub_agents: Vec::new(),
            };
            if entry.pending.load(Ordering::Relaxed) > 0 || outcome.running.is_some() || !outcome.queued.is_empty() {
                entry.stop.send_modify(|s| {
                    let generation = s.as_ref().map_or(1, |r| r.generation + 1);
                    *s = Some(StopRequest {
                        generation,
                        by: by.clone(),
                    });
                });
            }
            outcome
        };
        let mut outcome = stop_one(id, entry);
        if cascade {
            for (sub_id, sub) in agents.iter().filter(|(_, e)| e.agent.lead.as_ref() == Some(id)) {
                stop_one(sub_id, sub);
                outcome.sub_agents.push(sub_id.clone());
            }
            outcome.sub_agents.sort();
        }
        Ok(outcome)
    }

    /// 暂停一位员工（D-57）：手上这一轮马上停下（和叫停一样，记一行不成功的轮次），但不清掉排着的；
    /// 暂停期间来的消息留在收件箱里，恢复后接着做，停下的那一轮也重新做。`cascade` 时麾下小兵一起暂停。
    /// 已经暂停的再暂停不变。只在内存里：重启后都恢复正常。返回改过以后的状态（级联的小兵在后面）。
    pub fn pause_agent(
        &self,
        id: &AgentId,
        by: impl Into<String>,
        cascade: bool,
    ) -> Result<Vec<PauseState>, RuntimeError> {
        self.set_paused(id, Some(by.into()), cascade)
    }

    /// 恢复暂停的员工（D-57），排着的接着做。`cascade` 时麾下小兵一起恢复。没暂停的不变。
    pub fn resume_agent(&self, id: &AgentId, cascade: bool) -> Result<Vec<PauseState>, RuntimeError> {
        self.set_paused(id, None, cascade)
    }

    fn set_paused(&self, id: &AgentId, by: Option<String>, cascade: bool) -> Result<Vec<PauseState>, RuntimeError> {
        let agents = self.agents.read().unwrap_or_else(|p| p.into_inner());
        let entry = agents.get(id).ok_or_else(|| RuntimeError::UnknownAgent(id.clone()))?;
        let mut targets = vec![(id, entry)];
        if cascade {
            let mut subs: Vec<_> = agents
                .iter()
                .filter(|(_, e)| e.agent.lead.as_ref() == Some(id))
                .collect();
            subs.sort_by(|a, b| a.0.cmp(b.0));
            targets.extend(subs);
        }
        let mut states = Vec::new();
        for (agent_id, entry) in targets {
            // 已经暂停的再暂停：不换暂停人，也不推事件。
            let changed = entry.paused.send_if_modified(|p| {
                if p.is_some() == by.is_some() {
                    return false;
                }
                p.clone_from(&by);
                true
            });
            let paused_by = entry.paused.borrow().clone();
            if changed {
                self.shared.emit(RuntimeEvent::AgentPauseChanged {
                    agent_id: agent_id.clone(),
                    paused_by: paused_by.clone(),
                });
            }
            states.push(PauseState {
                agent_id: agent_id.clone(),
                paused_by,
            });
        }
        Ok(states)
    }

    /// 删掉各员工工作目录里放进去的这个附件（D-61）：`<工作目录>/attachments/<附件 id>/`。回删掉了几份；
    /// 删不掉的只记日志。附件本身由存储那边先删，这里只管副本。
    pub async fn remove_attachment_copies(&self, id: &ip_core::AttachmentId) -> usize {
        let workspaces: Vec<(AgentId, std::path::PathBuf)> = {
            let agents = self.agents.read().unwrap_or_else(|p| p.into_inner());
            agents
                .iter()
                .filter_map(|(agent, e)| e.workspace.clone().map(|w| (agent.clone(), w)))
                .collect()
        };
        let mut removed = 0;
        for (agent, workspace) in workspaces {
            match attachment_files::remove(&workspace, id).await {
                Ok(true) => removed += 1,
                Ok(false) => {}
                Err(e) => tracing::warn!(agent = %agent, attachment = %id, error = %e, "工作目录里的附件副本没删掉"),
            }
        }
        removed
    }

    /// 暂停着的员工（D-57），按 id 排。
    pub fn paused_agents(&self) -> Vec<PauseState> {
        let agents = self.agents.read().unwrap_or_else(|p| p.into_inner());
        let mut list: Vec<PauseState> = agents
            .iter()
            .filter_map(|(id, e)| {
                e.paused.borrow().clone().map(|by| PauseState {
                    agent_id: id.clone(),
                    paused_by: Some(by),
                })
            })
            .collect();
        list.sort_by(|a, b| a.agent_id.as_str().cmp(b.agent_id.as_str()));
        list
    }

    /// 停掉一个数字员工并从组织里拿掉（在线改组织，`docs/ip/m2-spec.md` D-42）。
    /// 他正在处理或还有没处理的工作时拒绝（`AgentBusy`），不打断进行中的一轮；空闲时关掉收件箱、等任务退出。
    /// 他的对话、任务和记忆都留在存储里。
    pub async fn remove_agent(&self, id: &AgentId) -> Result<Agent, RuntimeError> {
        let entry = {
            let mut agents = self.agents.write().unwrap_or_else(|p| p.into_inner());
            let Some(entry) = agents.get(id) else {
                return Err(RuntimeError::UnknownAgent(id.clone()));
            };
            if entry.pending.load(Ordering::Relaxed) > 0 {
                return Err(RuntimeError::AgentBusy(id.clone()));
            }
            agents.remove(id).expect("刚查到")
        };
        {
            let mut dir = self.shared.directory.write().unwrap_or_else(|p| p.into_inner());
            dir.agents.remove(id);
        }
        let AgentEntry { agent, inbox, task, .. } = entry;
        // 收件箱的发送端只有这一个（派活时临时克隆的发完就丢），关掉后员工任务读完就退出。
        drop(inbox);
        let _ = task.await;
        Ok(agent)
    }

    /// 改员工在星图上的样子（天体形态、小兵的石雕形态和材质），按 `looks.id` 找人。不影响他干活，忙的时候也能改。
    pub fn set_agent_looks(&self, looks: &Agent) -> Result<Agent, RuntimeError> {
        let copy = |a: &mut Agent| {
            a.celestial_style.clone_from(&looks.celestial_style);
            a.charm_style.clone_from(&looks.charm_style);
            a.charm_tone.clone_from(&looks.charm_tone);
        };
        let agent = {
            let mut agents = self.agents.write().unwrap_or_else(|p| p.into_inner());
            let entry = agents
                .get_mut(&looks.id)
                .ok_or_else(|| RuntimeError::UnknownAgent(looks.id.clone()))?;
            copy(&mut entry.agent);
            entry.listed()
        };
        let mut dir = self.shared.directory.write().unwrap_or_else(|p| p.into_inner());
        if let Some(a) = dir.agents.get_mut(&looks.id) {
            copy(a);
        }
        Ok(agent)
    }

    /// 手上还有工作（正在处理，或收件箱里还有没处理的）的员工，按 id 排。
    pub fn busy_agents(&self) -> Vec<AgentId> {
        let agents = self.agents.read().unwrap_or_else(|p| p.into_inner());
        let busy = agents.iter().filter(|(_, e)| e.pending.load(Ordering::Relaxed) > 0);
        let mut ids: Vec<AgentId> = busy.map(|(id, _)| id.clone()).collect();
        ids.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        ids
    }

    /// 当前所有数字员工。
    pub fn agents(&self) -> Vec<Agent> {
        let agents = self.agents.read().unwrap_or_else(|p| p.into_inner());
        let mut list: Vec<Agent> = agents.values().map(AgentEntry::listed).collect();
        list.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
        list
    }

    /// 岗位里手上待办最少的员工；一样多时取 id 最小的。岗位没有员工时返回 None。
    /// 组长麾下的小兵不算（D-50）：他们只接组长和人派的活。
    pub fn least_busy(&self, role: &RoleId) -> Option<AgentId> {
        let agents = self.agents.read().unwrap_or_else(|p| p.into_inner());
        agents
            .values()
            .filter(|e| &e.agent.role == role && !e.agent.is_sub_agent())
            .min_by(|a, b| {
                let (pa, pb) = (a.pending.load(Ordering::Relaxed), b.pending.load(Ordering::Relaxed));
                pa.cmp(&pb).then_with(|| a.agent.id.as_str().cmp(b.agent.id.as_str()))
            })
            .map(|e| e.agent.id.clone())
    }

    /// 把一条文字消息发给某个数字员工：先写入存储，再通知员工处理该对话。
    /// 返回写入的消息；员工的回复通过事件异步送达。
    pub async fn send(
        &self,
        to: &AgentId,
        thread_id: ThreadId,
        author: Author,
        text: impl Into<String>,
    ) -> Result<Message, RuntimeError> {
        self.send_with(to, thread_id, author, text, false).await
    }

    /// 同 `send`；`escalate` 为 true 时这一轮用岗位的升级模型（路由规则决定）。
    pub async fn send_with(
        &self,
        to: &AgentId,
        thread_id: ThreadId,
        author: Author,
        text: impl Into<String>,
        escalate: bool,
    ) -> Result<Message, RuntimeError> {
        self.send_attached(to, thread_id, author, text, Vec::new(), escalate)
            .await
    }

    /// 同 `send_with`，消息带着人上传的附件（D-51）。
    pub async fn send_attached(
        &self,
        to: &AgentId,
        thread_id: ThreadId,
        author: Author,
        text: impl Into<String>,
        attachments: Vec<ip_core::Attachment>,
        escalate: bool,
    ) -> Result<Message, RuntimeError> {
        if !self.has_agent(to) {
            return Err(RuntimeError::UnknownAgent(to.clone()));
        }
        let message = self.post_attached(thread_id.clone(), author, text, attachments).await?;
        self.dispatch(to, thread_id, escalate).await?;
        Ok(message)
    }

    /// 同 `post`，消息带着人上传的附件（D-51）。
    pub async fn post_attached(
        &self,
        thread_id: ThreadId,
        author: Author,
        text: impl Into<String>,
        attachments: Vec<ip_core::Attachment>,
    ) -> Result<Message, RuntimeError> {
        self.shared
            .post(Message::with_attachments(thread_id, author, text, attachments))
            .await
    }

    /// 只把消息写进对话，不通知任何员工（例如等人决定交给谁）。
    pub async fn post(
        &self,
        thread_id: ThreadId,
        author: Author,
        text: impl Into<String>,
    ) -> Result<Message, RuntimeError> {
        self.shared.post(Message::text(thread_id, author, text)).await
    }

    /// 写一条带类型的系统消息，不通知任何员工。
    pub async fn post_notice(
        &self,
        thread_id: ThreadId,
        notice: Notice,
        text: impl Into<String>,
    ) -> Result<Message, RuntimeError> {
        self.shared.post(Message::notice(thread_id, notice, text)).await
    }

    /// 通知员工处理某个对话（对话里的新消息已经写好）。
    pub async fn dispatch(&self, to: &AgentId, thread_id: ThreadId, escalate: bool) -> Result<(), RuntimeError> {
        self.shared.dispatch(to, thread_id, escalate).await
    }

    pub fn has_agent(&self, id: &AgentId) -> bool {
        self.agents.read().unwrap_or_else(|p| p.into_inner()).contains_key(id)
    }

    /// 广播一个事件（任务、审批等由服务层产生的变更）。
    pub fn publish(&self, event: RuntimeEvent) {
        self.shared.emit(event);
    }

    /// 登记一个岗位。没有员工的岗位也可以挂任务。启动员工时会自动登记它的岗位。
    pub fn add_role(&self, role: Role) {
        let id = role.id.clone();
        {
            let mut dir = self.shared.directory.write().unwrap_or_else(|p| p.into_inner());
            dir.roles.insert(id, role);
        }
        // 岗位改了（比如在线调高了预算，D-44）：用满的反馈该清的清掉（D-55）。
        if !self.shared.budget_contention().is_empty()
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            let shared = Arc::clone(&self.shared);
            handle.spawn(async move { shared.recheck_budget_caps().await });
        }
    }

    /// 从组织里拿掉一个岗位（在线删岗位，D-44）。调用方保证已经没有员工在这个岗位；之后不能再把任务派给它。
    pub fn remove_role(&self, id: &RoleId) {
        {
            let mut dir = self.shared.directory.write().unwrap_or_else(|p| p.into_inner());
            dir.roles.remove(id);
        }
        self.shared.budget_available(id);
    }

    /// 新建任务。指定了负责人时岗位取负责人的岗位；岗位或员工不存在时返回 `Invalid`。
    pub async fn create_task(&self, new: NewTask, created_by: Author) -> Result<Task, RuntimeError> {
        self.shared.create_task(new, created_by).await
    }

    /// 改任务状态、负责人或结果。换了负责人会通知新负责人；任务结束会回报派活的对话。
    pub async fn update_task(&self, id: &TaskId, update: TaskUpdate, by: &Author) -> Result<Task, RuntimeError> {
        self.shared.update_task(id, update, by).await
    }

    /// 人验收一个等验收的任务（D-41）：通过则结项并回报派活的对话，打回则退回进行中、叫负责人接着改。
    pub async fn review_task(
        &self,
        id: &TaskId,
        approved: bool,
        by: &Author,
        note: Option<&str>,
    ) -> Result<Task, RuntimeError> {
        self.shared.review_task(id, approved, by, note).await
    }

    /// 发一张审批卡片。
    pub async fn open_approval(&self, approval: Approval) -> Result<Approval, RuntimeError> {
        self.shared.open_approval(approval).await
    }

    /// 人选了一张高危操作卡片（D-67）：叫醒还停在那里等的一轮。那一轮已经不在了时回 false。
    pub fn answer_action(&self, approval: &Approval) -> bool {
        self.shared.answer_action(approval)
    }

    /// 正在等人批准的高危操作有几个。
    pub fn pending_actions(&self) -> usize {
        self.shared.action_waiters.len()
    }

    /// 启动时把上次进程留下的、还没人选的高危操作卡片按拒绝结掉：等它的那一轮已经不在了（D-67）。
    pub async fn expire_stale_actions(&self) -> Result<usize, RuntimeError> {
        let mut n = 0;
        for a in self.shared.store.approvals(true, 1000).await? {
            if !matches!(a.subject, ApprovalSubject::ActionApproval { .. }) {
                continue;
            }
            if let Ok(approval) = self
                .shared
                .store
                .resolve_approval(&a.id, ip_core::ACTION_DENY, "主机重启，那一轮已经结束")
                .await
            {
                self.shared.emit(RuntimeEvent::ApprovalChanged { approval });
                n += 1;
            }
        }
        Ok(n)
    }

    /// 不再等人批准：正在等的操作按没批准处理，之后要问人的一律直接拒绝，卡片都结掉。桌面版退出前调
    /// （`docs/ip/desktop.md` 4.1）：App 已经关了，没有人能再点批准，等下去只会耗到 60 秒的上限。
    pub async fn stop_asking(&self) {
        self.shared.action_waiters.close();
        if let Err(error) = self.expire_stale_actions().await {
            tracing::warn!(%error, "退出前没能结掉等人批准的卡片，下次启动时再结");
        }
    }

    /// 装上建、删临时小兵的一方（D-59）。组长的 `spawn_sub_agent` 经它建小兵，小兵的任务结项后经它收起。
    pub fn set_sub_agent_host(&self, host: Option<Arc<dyn sub_agents::SubAgentHost>>) {
        *self.shared.sub_agent_host.write().unwrap_or_else(|p| p.into_inner()) = host;
    }

    /// 停止所有员工：关闭收件箱，等正在进行的一轮做完。
    pub async fn shutdown(&self) {
        // 建小兵的一方一般拿着整个服务（也就拿着运行时）：先放掉，免得互相拿着谁都释放不了。
        self.set_sub_agent_host(None);
        let tasks: Vec<JoinHandle<()>> = {
            let mut agents = self.agents.write().unwrap_or_else(|p| p.into_inner());
            agents.drain().map(|(_, e)| e.task).collect()
        };
        for t in tasks {
            let _ = t.await;
        }
    }
}
