//! 存储：只追加事件日志、专用写任务批量提交、中文全文搜索。两种后端，打开时选，之后用法一样：
//!
//! - **PostgreSQL**（[`Store::connect`]，ToB 主机用）：方案见 `docs/ip/postgres-migration-plan.md`（backlog D-6）。
//!   只用标准 PostgreSQL，不装扩展。表都在一个 schema 里（默认 `ip`），连接时 `search_path` 指向它；
//!   和团队上下文系统（schema `tcms`）共用一个库、互不碰表。代码在 `pg.rs`、`writer.rs`、`schema.rs`、`tls.rs`。
//! - **SQLite**（[`Store::open_sqlite`]，桌面版用）：一个文件，见 `docs/ip/desktop.md` 8.1。代码在 `sqlite/`。
//!
//! 负责人：工程师 A。两种后端共同的规矩：
//!
//! - **写**：所有写入经一个专用任务和一条专用连接。它把同时到达的写请求合并进一个事务提交，
//!   调用方 `await` 结果；一个请求失败不影响同一批的其他请求。
//! - **读**：连接池里的连接，预编译语句按连接缓存。
//! - **只追加**：每次写入先记一条事件（`events` 表），再更新投影表（如 `messages`）；`events.seq` 按提交顺序递增。
//!
//! 两边各写各的 SQL 和迁移文件。加一种写入：`writer::Op` 加一项，两个写任务各实现一次（漏了编译不过）；
//! 加一种读取：`pg::Reader` 和 `sqlite::Reader` 各加一个同名方法。`tests.rs` 里的用例对两种后端各跑一遍。

#[cfg(any(test, feature = "import-sqlite"))]
mod import;
mod pg;
mod schema;
mod segment;
mod sqlite;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod tls;
mod writer;

use std::path::Path;
use std::sync::Arc;

use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod};
use ip_core::{
    AgentId, Approval, ApprovalId, Attachment, AttachmentId, Message, MessageId, PlanStep, RoleId, Task, TaskId,
    ThreadId,
};
use tokio::sync::oneshot;

#[cfg(any(test, feature = "import-sqlite"))]
pub use import::ImportReport;
pub use segment::{index_text, match_query, tokens};
pub use sqlite::{SCHEMA_VERSION as SQLITE_SCHEMA_VERSION, file as sqlite_file};
use tls::TlsMode;

/// 全库搜索时参与相关度排序的最近命中条数。SQLite 时是 2000；PostgreSQL 的 `ts_rank`
/// 逐条解析位置信息，2000 条要 7 毫秒左右，减到 1000。
pub const RANK_WINDOW: i64 = 1000;

/// 全库搜索时先只看最新的这么多条消息，见 [`Store::search`]。只有 PostgreSQL 后端用。
pub const SEARCH_RECENT_ROWS: i64 = 10_000;

/// 事件日志里的序号，单调递增。
pub type Seq = i64;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("数据库错误：{0}")]
    Db(#[from] tokio_postgres::Error),
    #[error("数据库错误：{0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("数据库是更新版本的程序建的（表结构第 {found} 版，这个程序只认到第 {known} 版），请升级程序")]
    SchemaTooNew { found: i64, known: i64 },
    #[error("数据库连接池：{0}")]
    Pool(String),
    #[error("数据库配置：{0}")]
    Config(String),
    #[error("序列化错误：{0}")]
    Json(#[from] serde_json::Error),
    #[error("消息 id 已存在：{0}")]
    DuplicateMessage(MessageId),
    #[error("事务提交失败，本批写入全部回滚：{0}")]
    Batch(String),
    #[error("存储已关闭")]
    Closed,
    #[error("找不到{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// 一条搜索结果。
#[derive(Clone, Debug, PartialEq, serde::Serialize, ts_rs::TS)]
#[ts(export)]
pub struct SearchHit {
    pub message_id: MessageId,
    pub thread_id: ThreadId,
    #[ts(type = "number")]
    pub at_ms: i64,
    pub text: String,
}

/// 对话列表的一项。
#[derive(Clone, Debug, PartialEq, serde::Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ThreadSummary {
    pub thread_id: ThreadId,
    #[ts(type = "number")]
    pub last_at_ms: i64,
    #[ts(type = "number")]
    pub message_count: i64,
    /// 最后一条文字消息的开头。
    pub preview: Option<String>,
    /// 最后回复的员工；还没有员工说过话（比如刚发出、员工还没回）时为空。
    pub last_agent_id: Option<AgentId>,
    /// 这个对话是怎么来的（`docs/ip/m2-spec.md` D-54）。存储只分得出 `direct` 和 `task`，
    /// `schedule`、`sub_agent` 由主机按定时任务表和员工表补上。旧主机没有这一项。
    #[ts(as = "Option<ThreadKind>", optional)]
    pub kind: ThreadKind,
}

/// 对话从哪来（D-54）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ThreadKind {
    /// 人发起的，或渠道里来的。
    #[default]
    Direct,
    /// 任务的执行对话（某个任务的 `thread_id` 是它）。
    Task,
    /// 定时任务开的。
    Schedule,
    /// 最后回复的是组长麾下的小兵（D-50）。
    SubAgent,
}

/// `list_threads` 怎么筛（D-54）。
#[derive(Clone, Debug, Default)]
pub struct ThreadFilter {
    /// 只要最后回复的是这位员工的。
    pub agent: Option<AgentId>,
    /// 不要最后回复的是这些员工的（主机拿来去掉小兵的对话）。
    pub exclude_agents: Vec<AgentId>,
}

/// 提炼的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryStatus {
    /// 有摘要。
    Ok,
    /// 提炼过了，没有值得记的。
    Empty,
    /// 提炼失败，到 `retry_after_ms` 之后再试。
    Failed,
}

impl MemoryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryStatus::Ok => "ok",
            MemoryStatus::Empty => "empty",
            MemoryStatus::Failed => "failed",
        }
    }

    fn parse(text: &str) -> Self {
        match text {
            "ok" => MemoryStatus::Ok,
            "empty" => MemoryStatus::Empty,
            _ => MemoryStatus::Failed,
        }
    }
}

/// 一个对话在一个岗位下的记忆摘要（`docs/ip/context-memory-design.md` 5.3）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadMemory {
    pub role_id: RoleId,
    pub thread_id: ThreadId,
    /// 提炼时这个对话最后一条消息的时间；对话之后又有新消息就要重新提炼。
    pub source_updated_ms: i64,
    pub generated_ms: i64,
    pub status: MemoryStatus,
    /// 给人看的短标题。
    pub slug: Option<String>,
    pub summary: Option<String>,
    /// 连续失败的次数；成功后归零。
    pub attempts: u32,
    pub retry_after_ms: Option<i64>,
}

/// 人要求的一条记忆更正（`docs/ip/context-memory-design.md` 5.6）：“记住……”“以后别……”“忘掉……”。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryNote {
    pub id: i64,
    pub role_id: RoleId,
    pub created_ms: i64,
    /// 在哪个对话里提的。
    pub thread_id: Option<ThreadId>,
    pub text: String,
    /// 哪一次合并用上了它；还没用上是 `None`。
    pub applied_ms: Option<i64>,
}

/// 外部会话和对话的绑定（`docs/ip/m2-spec.md` D-08）。走事件日志（`binding.put`）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Binding {
    /// `ip.yaml` 里的渠道名。
    pub channel: String,
    /// 外部会话 key，格式由渠道决定。
    pub conversation: String,
    pub thread_id: ThreadId,
    /// 粘住的员工；路由卡片还没人选时为空。
    pub agent_id: Option<AgentId>,
    /// 开启这段会话的外部用户 id（D-07 的 `requester`）。
    pub requester: String,
    pub created_at_ms: i64,
}

/// 发出去的一样东西（D-04）：防重发，以及更新卡片时要用的外部引用。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub channel: String,
    /// `message:<id>`、`card:<审批 id>`、`resolved:<审批 id>` 或 `report:<会话>:<文件名>:<哈希>`。
    pub item: String,
    pub conversation: String,
    /// 外部系统给的引用（Slack 消息的 ts）；失败时为空。
    pub external_ref: Option<String>,
    /// false 表示永久失败、已跳过。
    pub sent: bool,
    pub error: Option<String>,
    pub at_ms: i64,
}

/// 渠道确认之前存下的一个信封（#69），还没处理完。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    /// 外部系统给的 id，Slack 是 `envelope_id`。
    pub id: String,
    /// 原样的内容，由渠道自己解析。
    pub payload: String,
    /// 已经失败过几次。
    pub attempts: u32,
}

/// 一个信封处理的结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settle {
    /// 处理完了（成功，或按规则忽略）：标成 done，清掉内容，过了保留期删掉。
    Done,
    /// 这次没成，留着下次再试；失败次数加一。
    Failed(String),
    /// 重试多次仍失败，不再处理；标成 dropped 留着查，过了保留期删掉。
    GaveUp(String),
}

/// 事件日志里的一条。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredEvent {
    pub seq: Seq,
    /// `message.appended`、`approval.created` 等。
    pub kind: String,
    /// JSON；消息、任务、审批事件就是它们本身。
    pub payload: String,
}

/// 外部引擎在一个对话里的会话（`docs/ip/m2-spec.md` D-23）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineSession {
    pub agent_id: AgentId,
    pub thread_id: ThreadId,
    /// 引擎种类，如 `codex`。
    pub engine: String,
    /// 引擎自己的会话 id，下一轮用它续接。
    pub session_id: String,
    /// 已交给引擎的最后一条消息；下一轮只交它之后的新消息。
    pub last_message: MessageId,
    pub updated_at_ms: i64,
    /// 这个会话到上一轮为止累计报告的用量。续接时引擎报的是累计值，记账只记和它的差值。
    pub used: SessionUsage,
}

/// 引擎会话累计报告的 token 用量（`docs/ip/m2-spec.md` D-23）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionUsage {
    pub prompt_tokens: u32,
    pub cached_tokens: u32,
    pub cache_write_tokens: u32,
    pub completion_tokens: u32,
}

/// 一轮工作的记录（`turns` 表，`docs/ip/progress-design.md` 2.1）。成功和失败的轮次都记。
#[derive(Clone, Debug, PartialEq)]
pub struct TurnRecord {
    pub agent_id: AgentId,
    pub role_id: RoleId,
    pub thread_id: ThreadId,
    /// 从开始处理到结束，不含在收件箱里排队的时间。
    pub started_ms: i64,
    pub finished_ms: i64,
    /// 调了几次模型；外部引擎按引擎报的步数。
    pub steps: u32,
    pub ok: bool,
    pub cost_usd: f64,
    /// 失败的原因，最多 [`TURN_ERROR_CHARS`] 个字。
    pub error: Option<String>,
}

impl TurnRecord {
    pub fn active_ms(&self) -> i64 {
        (self.finished_ms - self.started_ms).max(0)
    }
}

/// 失败原因最多记这么多字。
pub const TURN_ERROR_CHARS: usize = 300;

/// 员工自报的计划（`plans` 表，`docs/ip/m2-spec.md` D-45）：每个对话一份，每次整个换掉。
#[derive(Clone, Debug, PartialEq)]
pub struct PlanRecord {
    pub thread_id: ThreadId,
    pub agent_id: AgentId,
    pub steps: Vec<PlanStep>,
    /// 员工写的这次改了什么。
    pub explanation: Option<String>,
    /// 第一次列计划的时刻。
    pub created_ms: i64,
    pub updated_ms: i64,
    /// 交过几次（第一次列是 1）。
    pub revisions: u32,
    /// 第一次列的步数。
    pub first_total: u32,
    /// 做完的步数最后一次变化（多做完一步，或改计划时变少）的时刻；还没做完过一步时为空。
    /// 主机按这一刻的速度估剩下的时间（F-27 ①）。
    pub done_ms: Option<i64>,
}

/// 一个对话里已经结束的各轮加起来。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurnTotals {
    pub turns: u32,
    pub steps: u32,
    /// 各轮用时之和。
    pub active_ms: i64,
    pub last_finished_ms: i64,
}

/// 连哪个库、用哪个 schema。
#[derive(Clone)]
pub struct DbConfig {
    /// 连接串，`postgres://user:password@host:5432/db`。含密码，从环境变量读，不进 `ip.yaml`。
    pub url: String,
    /// I.P. 的表放在这个 schema 里，只能是小写字母、数字和下划线。
    pub schema: String,
    /// 读连接池的大小。写入另有一条专用连接。
    pub max_connections: usize,
}

impl DbConfig {
    pub const DEFAULT_SCHEMA: &'static str = "ip";
    pub const DEFAULT_MAX_CONNECTIONS: usize = 8;

    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            schema: Self::DEFAULT_SCHEMA.to_string(),
            max_connections: Self::DEFAULT_MAX_CONNECTIONS,
        }
    }

    /// 解析连接串，返回 tokio-postgres 的配置和 TLS 连接器（`sslmode`、`sslrootcert` 见 `tls` 模块）。
    fn pg_config(&self) -> Result<(tokio_postgres::Config, tls::Tls, TlsMode)> {
        let valid = !self.schema.is_empty()
            && self.schema.len() <= 63
            && self.schema.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            && self
                .schema
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !valid {
            return Err(StoreError::Config(format!(
                "schema 名 {:?} 只能用小写字母、数字和下划线，不能以数字开头",
                self.schema
            )));
        }
        let (mut config, tls, mode) = tls::parse(&self.url)?;
        // plan_cache_mode：预编译语句执行几次以后 PostgreSQL 会改用不看参数值的通用计划，
        // 搜索的范围条件（`pos > $5`）这时会选错索引，p95 从 7 毫秒涨到 12 毫秒以上。每次按参数重新规划。
        config.options(format!(
            "-c search_path={} -c plan_cache_mode=force_custom_plan",
            self.schema
        ));
        if config.get_application_name().is_none() {
            config.application_name("ip");
        }
        Ok((config, tls, mode))
    }
}

/// 不打印连接串：里面有密码。
impl std::fmt::Debug for DbConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbConfig")
            .field("url", &"<redacted>")
            .field("schema", &self.schema)
            .field("max_connections", &self.max_connections)
            .finish()
    }
}

/// 存储的句柄，可以克隆后在多个任务间共享。
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    // 先丢读连接，再丢写任务的句柄：SQLite 的最后一条连接由写线程关，关的时候把 WAL 并回主文件。
    reads: Reads,
    writer: writer::Handle,
    /// 测试用的临时库：最后一个句柄丢掉时删掉。
    _guard: Option<Guard>,
}

type Guard = Arc<dyn Send + Sync>;

/// 读取走哪种后端。写入都经 [`writer::Handle`]，由各自的写任务执行。
enum Reads {
    Postgres(pg::Reader),
    Sqlite(sqlite::Reader),
}

/// 把一次读取交给打开时选的后端，两边的方法同名同参数。
macro_rules! read {
    ($store:ident . $method:ident ( $($arg:expr),* )) => {
        match &$store.inner.reads {
            Reads::Postgres(reader) => reader.$method($($arg),*).await,
            Reads::Sqlite(reader) => reader.$method($($arg),*).await,
        }
    };
}

impl Store {
    /// 连上 PostgreSQL，schema 不存在时建出来，跑完迁移，启动写任务。
    pub async fn connect(config: &DbConfig) -> Result<Self> {
        Self::connect_with_guard(config, None).await
    }

    async fn connect_with_guard(config: &DbConfig, guard: Option<Guard>) -> Result<Self> {
        let (pg, tls, mode) = config.pg_config()?;
        tracing::info!(tls = ?mode, schema = %config.schema, "连接数据库");
        let (mut client, connection) = pg.connect(tls.clone()).await?;
        tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::warn!(%error, "数据库写连接断开");
            }
        });
        schema::migrate(&mut client, &config.schema).await?;
        let manager = Manager::from_config(
            pg,
            tls,
            ManagerConfig {
                recycling_method: RecyclingMethod::Fast,
            },
        );
        let readers = Pool::builder(manager)
            .max_size(config.max_connections.max(1))
            .build()
            .map_err(|e| StoreError::Pool(e.to_string()))?;
        Ok(Self {
            inner: Arc::new(Inner {
                reads: Reads::Postgres(pg::Reader::new(readers)),
                writer: writer::spawn(client, &config.schema),
                _guard: guard,
            }),
        })
    }

    /// 打开一个 SQLite 文件，没有时建出来，跑完迁移，启动写线程。上一级目录要已经存在。
    ///
    /// 文件是更新版本的程序建的时返回 [`StoreError::SchemaTooNew`]，不动它。
    pub async fn open_sqlite(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_sqlite_with_guard(path.as_ref(), None).await
    }

    async fn open_sqlite_with_guard(path: &Path, guard: Option<Guard>) -> Result<Self> {
        tracing::info!(path = %path.display(), "打开 SQLite 数据库");
        let (reader, writer) = sqlite::open(path, guard.clone()).await?;
        Ok(Self {
            inner: Arc::new(Inner {
                reads: Reads::Sqlite(reader),
                writer,
                _guard: guard,
            }),
        })
    }

    /// 追加一条消息，返回它在事件日志里的序号。
    pub async fn append_message(&self, message: Message) -> Result<Seq> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::AppendMessage { message, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 新建或整体更新一个任务。
    pub async fn put_task(&self, task: Task) -> Result<Seq> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutTask { task, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 只在任务的版本还是 `expected`（[`Store::task_versioned`] 读到的）时整体更新，返回新版本；
    /// 期间被别人改过时不写，返回 `None`。读改写任务都走这个，不会覆盖别人刚写的（#111 第 1 条）。
    pub async fn put_task_if(&self, task: Task, expected: Seq) -> Result<Option<Seq>> {
        let (reply, receive) = oneshot::channel();
        self.inner
            .writer
            .send(writer::Op::PutTaskIf { task, expected, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 任务和它现在的版本（最后一次写入的事件序号），给 [`Store::put_task_if`] 用。
    pub async fn task_versioned(&self, id: &TaskId) -> Result<Option<(Task, Seq)>> {
        read!(self.task_versioned(id))
    }

    pub async fn task(&self, id: &TaskId) -> Result<Option<Task>> {
        read!(self.task(id))
    }

    /// 以这个对话为执行对话的任务（没有则为 `None`）。走索引 `tasks_by_thread`。
    pub async fn task_by_thread(&self, thread: &ThreadId) -> Result<Option<Task>> {
        read!(self.task_by_thread(thread))
    }

    /// 从这个对话派出去的任务（`origin_thread_id` 是它），按创建先后。走索引 `tasks_by_origin_thread`。
    pub async fn tasks_from_thread(&self, origin: &ThreadId) -> Result<Vec<Task>> {
        read!(self.tasks_from_thread(origin))
    }

    /// 最近更新的任务，新的在前。`open_only` 时不含已完成和已取消的。
    pub async fn tasks(&self, open_only: bool, limit: usize) -> Result<Vec<Task>> {
        read!(self.tasks(open_only, limit))
    }

    /// 写一项设置（如控制台保存的路由规则）。整体覆盖，每次写都记一条事件，可追溯历史版本。
    pub async fn put_setting(&self, key: impl Into<String>, value: serde_json::Value) -> Result<Seq> {
        self.put_settings(vec![(key.into(), value)]).await
    }

    /// 几项设置一起写：要么都写进去，要么都没写。每项各记一条事件，返回最后一条的序号。
    pub async fn put_settings(&self, values: Vec<(String, serde_json::Value)>) -> Result<Seq> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutSettings { values, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    pub async fn setting(&self, key: &str) -> Result<Option<serde_json::Value>> {
        read!(self.setting(key))
    }

    /// 新建一张审批卡片。
    pub async fn put_approval(&self, approval: Approval) -> Result<Seq> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutApproval { approval, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 选定审批卡片的一个选项。已经被选过时返回 `Conflict`，保证只生效一次。
    pub async fn resolve_approval(&self, id: &ApprovalId, choice: u32, by: impl Into<String>) -> Result<Approval> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::ResolveApproval {
            id: id.clone(),
            choice,
            by: by.into(),
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 审批卡片，新的在前。`pending_only` 时只含待处理的。
    pub async fn approvals(&self, pending_only: bool, limit: usize) -> Result<Vec<Approval>> {
        read!(self.approvals(pending_only, limit))
    }

    /// 全文搜索，按相关度排序。`thread` 给出时只搜这个对话。
    ///
    /// 只在最近的 [`RANK_WINDOW`] 条命中里排相关度：常见词可能命中上万条，
    /// 全部算分会让延迟随历史线性增长。只搜一个对话时不限。
    ///
    /// PostgreSQL 上不限对话时先只看最新的 [`SEARCH_RECENT_ROWS`] 条消息，命中凑不够 [`RANK_WINDOW`] 条再把范围放大四倍，
    /// 直到覆盖全部历史。短语匹配要逐条读出命中消息的位置信息，常见词在全部历史里命中上万条时要十几毫秒；
    /// 这样常见词在最近的消息里就凑够了，少见的词命中本来就少，多搜几次也快。
    /// SQLite 的全文索引本来就能从新到旧取，不用这一步。两边算相关度的公式不同（`ts_rank` 和 bm25），排序会有细微差别。
    pub async fn search(&self, query: &str, thread: Option<&ThreadId>, limit: usize) -> Result<Vec<SearchHit>> {
        read!(self.search(query, thread, limit))
    }

    /// 一个对话里 `before_ms` 之前（不含）最近的 `limit` 条消息，按时间正序返回。
    pub async fn thread_messages(
        &self,
        thread: &ThreadId,
        before_ms: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        read!(self.thread_messages(thread, before_ms, limit))
    }

    /// 外部会话还没有绑定时写入 `binding`；已经有了就返回已有的（D-03）。
    pub async fn claim_binding(&self, binding: Binding) -> Result<Binding> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::ClaimBinding { binding, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 绑定里还没记员工时补上（D-05），返回现在的绑定；没有这个绑定时返回 `None`。
    pub async fn set_binding_agent(
        &self,
        channel: &str,
        conversation: &str,
        agent: &AgentId,
    ) -> Result<Option<Binding>> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::SetBindingAgent {
            channel: channel.to_string(),
            conversation: conversation.to_string(),
            agent: agent.clone(),
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    pub async fn binding(&self, channel: &str, conversation: &str) -> Result<Option<Binding>> {
        read!(self.binding(channel, conversation))
    }

    /// 对话绑定的外部会话（一个对话最多绑一个）。
    pub async fn binding_by_thread(&self, thread: &ThreadId) -> Result<Option<Binding>> {
        read!(self.binding_by_thread(thread))
    }

    /// 第一次见到这个去重 key 时返回 true（D-03 第 1 步）。
    pub async fn remember_inbound(&self, channel: &str, key: &str) -> Result<bool> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::RememberInbound {
            channel: channel.to_string(),
            key: key.to_string(),
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 这个去重 key 是否已经记过。只读，不记。
    pub async fn inbound_seen(&self, channel: &str, key: &str) -> Result<bool> {
        read!(self.inbound_seen(channel, key))
    }

    /// 确认外部系统之前，把收到的信封原样存下（#69）。同一个 id 已经存过（不管处理完没有）时返回 false，
    /// 不覆盖。返回时已经提交。
    pub async fn stash_envelope(&self, channel: &str, id: &str, payload: &str) -> Result<bool> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::StashEnvelope {
            channel: channel.to_string(),
            id: id.to_string(),
            payload: payload.to_string(),
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 存下了、还没处理完的信封，按收到的先后，最多 `limit` 个。
    pub async fn pending_envelopes(&self, channel: &str, limit: usize) -> Result<Vec<Envelope>> {
        read!(self.pending_envelopes(channel, limit))
    }

    /// 记下一个信封的处理结果。
    pub async fn settle_envelope(&self, channel: &str, id: &str, settle: Settle) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::SettleEnvelope {
            channel: channel.to_string(),
            id: id.to_string(),
            settle,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 删掉早于 `before_ms` 的去重记录和处理完、放弃了的信封，返回删了几条。
    pub async fn prune_inbound(&self, before_ms: i64) -> Result<usize> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PruneInbound { before_ms, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    pub async fn put_delivery(&self, delivery: Delivery) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutDelivery { delivery, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    pub async fn delivery(&self, channel: &str, item: &str) -> Result<Option<Delivery>> {
        read!(self.delivery(channel, item))
    }

    /// 投递器读到事件日志的哪个位置；从没记过时返回 `None`。
    pub async fn cursor(&self, channel: &str) -> Result<Option<Seq>> {
        read!(self.cursor(channel))
    }

    /// 记下投递器读到的位置。不写事件：否则投递器读到自己写的事件又会推进游标，没完没了。
    pub async fn put_cursor(&self, channel: &str, seq: Seq) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutCursor {
            channel: channel.to_string(),
            seq,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// `after` 之后的事件，按顺序，最多 `limit` 条。
    pub async fn events_after(&self, after: Seq, limit: usize) -> Result<Vec<StoredEvent>> {
        read!(self.events_after(after, limit))
    }

    pub async fn approval(&self, id: &ApprovalId) -> Result<Option<Approval>> {
        read!(self.approval(id))
    }

    /// 记一轮工作（`docs/ip/progress-design.md` 2.1）。
    pub async fn record_turn(&self, turn: TurnRecord) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::RecordTurn { turn, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 换上一个对话的计划：没有就新建，有了就整个换掉、`revisions` 加一，第一次的时刻和步数留着。回复存下的样子。
    pub async fn put_plan(
        &self,
        thread: ThreadId,
        agent: AgentId,
        steps: Vec<PlanStep>,
        explanation: Option<String>,
        at_ms: i64,
    ) -> Result<PlanRecord> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutPlan {
            thread,
            agent,
            steps,
            explanation,
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 存一个附件（D-51）。`attachment.id` 要是新的；内容上传以后不改。
    pub async fn put_attachment(
        &self,
        attachment: Attachment,
        sha256: String,
        data: Vec<u8>,
        uploaded_by: impl Into<String>,
        at_ms: i64,
    ) -> Result<()> {
        self.put_attachment_with_text(attachment, sha256, data, None, uploaded_by, at_ms)
            .await
    }

    /// 同 [`put_attachment`](Self::put_attachment)，带上 PDF、Word 转出来的文字（D-56）。
    pub async fn put_attachment_with_text(
        &self,
        attachment: Attachment,
        sha256: String,
        data: Vec<u8>,
        text: Option<String>,
        uploaded_by: impl Into<String>,
        at_ms: i64,
    ) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutAttachment {
            attachment,
            sha256,
            data,
            text,
            uploaded_by: uploaded_by.into(),
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 这些附件转出来的文字（D-56）；没转过、没转出字、找不到的不在结果里。
    pub async fn attachment_texts(
        &self,
        ids: &[AttachmentId],
    ) -> Result<std::collections::HashMap<AttachmentId, String>> {
        read!(self.attachment_texts(ids))
    }

    /// 删掉一个附件（D-61）：只留说明，内容和转出来的文字清空，记下谁、什么时候删的。回删掉的附件的说明；
    /// 没有这个附件时为 `None`。删过的再删照样回说明，删除时刻和删除人不变。
    pub async fn delete_attachment(
        &self,
        id: &AttachmentId,
        by: impl Into<String>,
        at_ms: i64,
    ) -> Result<Option<Attachment>> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::DeleteAttachment {
            id: id.clone(),
            by: by.into(),
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 这些附件里已经删掉了的（D-61）。
    pub async fn deleted_attachments(&self, ids: &[AttachmentId]) -> Result<std::collections::HashSet<AttachmentId>> {
        read!(self.deleted_attachments(ids))
    }

    /// 附件的说明，不带内容；没有这个附件或已经删掉了（D-61）时为 `None`。
    pub async fn attachment(&self, id: &AttachmentId) -> Result<Option<Attachment>> {
        read!(self.attachment(id))
    }

    /// 这些附件的说明和内容；找不到的、删掉了的（D-61）不在结果里。
    pub async fn attachment_data(
        &self,
        ids: &[AttachmentId],
    ) -> Result<std::collections::HashMap<AttachmentId, (Attachment, Vec<u8>)>> {
        read!(self.attachment_data(ids))
    }

    /// 这些对话的计划；没有计划的对话不在结果里。
    pub async fn plans_for_threads(
        &self,
        threads: &[ThreadId],
    ) -> Result<std::collections::HashMap<ThreadId, PlanRecord>> {
        read!(self.plans_for_threads(threads))
    }

    /// 这些对话里已经结束的各轮加起来；还没有记录的对话不在结果里。
    pub async fn turn_totals(&self, threads: &[ThreadId]) -> Result<std::collections::HashMap<ThreadId, TurnTotals>> {
        read!(self.turn_totals(threads))
    }

    /// 这些对话里的全部轮次，按对话、开始时间排。
    pub async fn turns_in_threads(&self, threads: &[ThreadId]) -> Result<Vec<TurnRecord>> {
        read!(self.turns_in_threads(threads))
    }

    /// 这个岗位最近结束的轮次，新的在前。`ok_only` 时只要成功的。
    pub async fn recent_turns(&self, role: &RoleId, ok_only: bool, limit: usize) -> Result<Vec<TurnRecord>> {
        read!(self.recent_turns(role, ok_only, limit))
    }

    /// 这些员工各自最近结束的一轮；还没跑过的员工不在结果里。
    pub async fn last_turns(&self, agents: &[AgentId]) -> Result<Vec<TurnRecord>> {
        read!(self.last_turns(agents))
    }

    /// 从 `since_ms` 起结束的轮次，按岗位加起来的费用（美元）。
    pub async fn turn_cost_since(&self, since_ms: i64) -> Result<std::collections::HashMap<RoleId, f64>> {
        read!(self.turn_cost_since(since_ms))
    }

    /// 这个岗位从 `since_ms` 起做完的任务，最近做完的在前。
    pub async fn done_tasks(&self, role: &RoleId, since_ms: i64, limit: usize) -> Result<Vec<Task>> {
        read!(self.done_tasks(role, since_ms, limit))
    }

    /// 这些对话里员工提问卡片（`agent_question`）发出的时刻，不论选没选；按对话、时间排。
    pub async fn question_times(&self, threads: &[ThreadId]) -> Result<Vec<(ThreadId, i64)>> {
        read!(self.question_times(threads))
    }

    /// 写入或覆盖某员工在某对话里的团队上下文状态（`docs/ip/team-context.md` 第 3 节）：手上有哪些条目、
    /// 追加过哪些更新说明。内容由运行时定，这里只存 JSON。不写事件日志。
    pub async fn put_team_thread(
        &self,
        agent: &AgentId,
        thread: &ThreadId,
        state: serde_json::Value,
        at_ms: i64,
    ) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutTeamThread {
            agent: agent.clone(),
            thread: thread.clone(),
            state,
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 某员工在某对话里的团队上下文状态；还没有时为 `None`。
    pub async fn team_thread(&self, agent: &AgentId, thread: &ThreadId) -> Result<Option<serde_json::Value>> {
        read!(self.team_thread(agent, thread))
    }

    /// 写入或更新某员工在某对话里的引擎会话。
    pub async fn put_engine_session(&self, session: EngineSession) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner
            .writer
            .send(writer::Op::PutEngineSession { session, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    pub async fn engine_session(&self, agent: &AgentId, thread: &ThreadId) -> Result<Option<EngineSession>> {
        read!(self.engine_session(agent, thread))
    }

    /// 写入或覆盖一条对话记忆；使用计数不受影响。
    pub async fn put_thread_memory(&self, memory: ThreadMemory) -> Result<()> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::PutThreadMemory { memory, reply })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 抹掉对话记忆的内容（行留着，记成“没什么可记的”，对话没有新消息就不会再提炼）。返回抹了几条。
    /// `role` 和 `thread` 都给时抹一条；只给一个时抹这个岗位的全部，或这个对话在各岗位下的全部。
    pub async fn forget_thread_memories(&self, role: Option<&RoleId>, thread: Option<&ThreadId>) -> Result<usize> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::ForgetThreadMemories {
            role: role.cloned(),
            thread: thread.cloned(),
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 删更正笔记：给了编号删一条，没给删这个岗位的全部。返回删了几条。
    pub async fn delete_memory_notes(&self, role: &RoleId, id: Option<i64>) -> Result<usize> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::DeleteMemoryNotes {
            role: role.clone(),
            id,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 一个岗位有摘要的对话记忆连同使用次数和最近使用时间，最近生成的在前。给控制台看。
    pub async fn thread_memories_with_usage(
        &self,
        role: &RoleId,
        limit: usize,
    ) -> Result<Vec<(ThreadMemory, u32, Option<i64>)>> {
        read!(self.thread_memories_with_usage(role, limit))
    }

    /// 记一条人要求的记忆更正，返回它的编号。不写事件日志。
    pub async fn add_memory_note(
        &self,
        role: &RoleId,
        thread: Option<&ThreadId>,
        text: &str,
        at_ms: i64,
    ) -> Result<i64> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::AddMemoryNote {
            role: role.clone(),
            thread: thread.cloned(),
            text: text.to_owned(),
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 一个岗位 `since_ms` 之后（含）记下的更正，旧的在前，最多取最近 `limit` 条。
    pub async fn memory_notes(&self, role: &RoleId, since_ms: i64, limit: usize) -> Result<Vec<MemoryNote>> {
        read!(self.memory_notes(role, since_ms, limit))
    }

    /// 撤回一个对话记下的更正（人关掉了这个对话的记忆）：还没合并用上的直接删；已经合并进岗位记忆的
    /// 标上撤回时间，下一次合并时从岗位记忆里拿掉，见 [`Store::revoked_memory_notes`]。返回涉及几条。
    pub async fn revoke_thread_memory_notes(&self, thread: &ThreadId, at_ms: i64) -> Result<usize> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::RevokeThreadMemoryNotes {
            thread: thread.clone(),
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 一个岗位被撤回、但岗位记忆里可能还留着的更正：编号和原文，旧的在前。合并成功后按编号删掉。
    pub async fn revoked_memory_notes(&self, role: &RoleId) -> Result<Vec<(i64, String)>> {
        read!(self.revoked_memory_notes(role))
    }

    /// 一个岗位还没被合并用上的更正有多少条。
    pub async fn pending_memory_note_count(&self, role: &RoleId) -> Result<usize> {
        read!(self.pending_memory_note_count(role))
    }

    /// 合并成功后，把用上的更正标成已处理。
    pub async fn apply_memory_notes(&self, role: &RoleId, ids: Vec<i64>, at_ms: i64) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::ApplyMemoryNotes {
            role: role.clone(),
            ids,
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 记一次“这条对话记忆被员工读过”：使用次数加一，记下时间。合并时按它排序和淘汰。
    /// 返回这条记忆在不在。和提炼结果一样不写事件日志。
    pub async fn touch_thread_memory(&self, role: &RoleId, thread: &ThreadId, at_ms: i64) -> Result<bool> {
        let (reply, receive) = oneshot::channel();
        self.inner.writer.send(writer::Op::TouchThreadMemory {
            role: role.clone(),
            thread: thread.clone(),
            at_ms,
            reply,
        })?;
        receive.await.map_err(|_| StoreError::Closed)?
    }

    /// 一条对话记忆被读过几次、最近一次是什么时候。
    pub async fn thread_memory_usage(&self, role: &RoleId, thread: &ThreadId) -> Result<Option<(u32, Option<i64>)>> {
        read!(self.thread_memory_usage(role, thread))
    }

    pub async fn thread_memory(&self, role: &RoleId, thread: &ThreadId) -> Result<Option<ThreadMemory>> {
        read!(self.thread_memory(role, thread))
    }

    /// 一个岗位有摘要的对话记忆，最近生成的在前。
    pub async fn thread_memories(&self, role: &RoleId, limit: usize) -> Result<Vec<ThreadMemory>> {
        read!(self.thread_memories(role, limit))
    }

    /// 在一个岗位有摘要的对话记忆里找：`terms` 里每个词都要出现在标题或正文里（英文字母不分大小写），
    /// 最近生成的在前。没有词时返回空。
    pub async fn search_thread_memories(
        &self,
        role: &RoleId,
        terms: &[String],
        limit: usize,
    ) -> Result<Vec<ThreadMemory>> {
        read!(self.search_thread_memories(role, terms, limit))
    }

    /// 合并岗位记忆时选哪些对话摘要（`docs/ip/context-memory-design.md` 5.4）：有摘要的，
    /// 最近一次被用到（没被用过的看生成时间）不早于 `active_since_ms`；用得多的在前，其次是近的。
    pub async fn thread_memories_for_consolidation(
        &self,
        role: &RoleId,
        active_since_ms: i64,
        limit: usize,
    ) -> Result<Vec<ThreadMemory>> {
        read!(self.thread_memories_for_consolidation(role, active_since_ms, limit))
    }

    /// 最后一条消息落在 `[from_ms, until_ms]` 里的对话，新的在前。提炼记忆时用来找“凉下来”的对话。
    pub async fn threads_last_active_between(
        &self,
        from_ms: i64,
        until_ms: i64,
        limit: usize,
    ) -> Result<Vec<ThreadSummary>> {
        read!(self.threads_last_active_between(from_ms, until_ms, limit))
    }

    /// 最近有消息的 `limit` 个对话，新的在前。
    pub async fn recent_threads(&self, limit: usize) -> Result<Vec<ThreadSummary>> {
        self.threads_where(limit, &ThreadFilter::default()).await
    }

    /// 按 [`ThreadFilter`] 筛过的最近 `limit` 个对话，新的在前；带上是不是任务的执行对话（D-54）。
    /// 是不是任务对话按任务 JSON 的 `thread_id` 查（`tasks_by_thread` 索引）。
    pub async fn threads_where(&self, limit: usize, filter: &ThreadFilter) -> Result<Vec<ThreadSummary>> {
        read!(self.threads_where(limit, filter))
    }

    /// 事件日志的最大序号；空库为 0。
    pub async fn last_seq(&self) -> Result<Seq> {
        read!(self.last_seq())
    }

    /// 重新统计各表的数据分布，让查询规划器选对索引。平时由 autovacuum 做；
    /// 一次写进大量数据（导入旧库、基准）之后马上要查时手动调一次。SQLite 后端的查询不靠统计信息，什么都不做。
    pub async fn analyze(&self) -> Result<()> {
        read!(self.analyze())
    }

    /// 所有表（含索引）占的字节数；SQLite 是整个文件的大小。给基准用。
    pub async fn size_bytes(&self) -> Result<i64> {
        read!(self.size_bytes())
    }
}

fn limit_param(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

/// 库里存的是 BIGINT；超出 u32 的按上限算（实际不会出现）。
fn to_u32(value: i64) -> u32 {
    u32::try_from(value.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
