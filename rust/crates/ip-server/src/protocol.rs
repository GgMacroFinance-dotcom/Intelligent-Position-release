//! WebSocket 协议的消息格式。类型由 ts-rs 导出到 `web/src/types`，前端直接引用。

use ip_core::{
    AgentId, ApprovalId, Attachment, AttachmentId, Lifecycle, Message, RoleId, TaskId, TaskStatus, ThreadId,
};
use ip_router::{Decision, RouterSpec};
use ip_runtime::RuntimeEvent;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// 客户端发来的一帧：可选的请求 id（原样带回）加上请求本身。
/// 请求里的字段因此不能叫 `id`，指代对象时用 `task_id`、`approval_id` 这类名字。
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Envelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<Value>,
    /// 发给哪个节点（`docs/ip/m2-spec.md` D-68）。只在打开了总控（`hub:`）的主机上有意义：
    /// 省略或 `local` 是总控自己，其他值由总控转给那个节点。设备、通知、推送和节点管理的请求总在总控上处理，
    /// 带了也忽略（`node_wire::hub_local`）。`*` 是问总控和所有节点（第 3 步），只用于只读的列表请求
    /// （`node_wire::fanout_allowed`），回 `NodeReply[]`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub node: Option<String>,
    #[serde(flatten)]
    pub request: Request,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Request {
    /// 回复 `Role[]`。
    ListRoles,
    /// 回复 `Agent[]`。
    ListAgents,
    /// 回复 `SpendToday`：今天（UTC）各岗位和语义分派的模型费用。
    SpendToday,
    /// 回复 `ProgressBoard`：每位员工手上的事做到哪了、要人看的时间点（`docs/ip/m2-spec.md` D-43）。
    ListProgress,
    /// 回复 `ThreadSummary[]`，新的在前，每个带 `kind`（D-54）。默认不带组长麾下小兵的对话：
    /// `include_sub_agents: true` 时带上；给了 `agent_id` 时只要最后回复的是这位员工的（小兵面板拉自己的对话用）。
    ListThreads {
        #[serde(default)]
        #[ts(optional)]
        limit: Option<usize>,
        #[serde(default)]
        #[ts(optional)]
        agent_id: Option<AgentId>,
        #[serde(default)]
        #[ts(optional)]
        include_sub_agents: Option<bool>,
    },
    /// 回复 `Message[]`，按时间正序。
    History {
        thread_id: ThreadId,
        #[serde(default)]
        #[ts(optional, type = "number")]
        before_ms: Option<i64>,
        #[serde(default)]
        #[ts(optional)]
        limit: Option<usize>,
    },
    /// 回复 `SearchHit[]`。
    Search {
        query: String,
        #[serde(default)]
        #[ts(optional)]
        thread_id: Option<ThreadId>,
        #[serde(default)]
        #[ts(optional)]
        limit: Option<usize>,
    },
    /// 试一试路由：这句话会分给谁。回复 `Decision`，不发送。
    Route {
        text: String,
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
    },
    /// 回复 `RulesView`：当前生效的路由规则和它的来源。
    ListRules,
    /// 保存一整套路由规则，校验通过后立即生效并持久化，回复保存后的 `RouterSpec`。
    /// `accepted_draft` 是这次采纳的草案 id，保存成功后从草案里移除。
    SaveRules {
        spec: RouterSpec,
        #[serde(default)]
        #[ts(optional)]
        accepted_draft: Option<String>,
    },
    /// 回复 `RuleDraft[]`，新的在前。
    ListRuleDrafts,
    /// 回复 `ScheduleView[]`：定时任务、下次运行时间、上次运行结果。
    ListSchedules,
    /// 立即运行一次定时任务（不影响原定的下次运行），回复 `SendResult`。
    RunSchedule { schedule_id: String },
    /// 新建一条定时任务，或按 id 整个替换（ip.yaml 里的也行，D-46，要“管理”权限）。校验和 ip.yaml 一样，
    /// 改动存数据库、不写回 ip.yaml，立即按新的 cron 排下次运行。回复改完后的 `ScheduleView[]`。
    SaveSchedule { schedule: crate::schedule::ScheduleSpec },
    /// 启用或停用一条定时任务（D-46，要“管理”权限）。回复改完后的 `ScheduleView[]`。
    SetScheduleEnabled { schedule_id: String, enabled: bool },
    /// 删掉一条定时任务（D-46，要“管理”权限），ip.yaml 里的也行。上次运行的记录留着。回复改完后的 `ScheduleView[]`。
    DeleteSchedule { schedule_id: String },
    /// 忽略一条草案，回复剩下的 `RuleDraft[]`。
    DismissRuleDraft { draft_id: String },
    /// 回复 `Task[]`，最近更新的在前。
    ListTasks {
        /// 只要未完成的。
        #[serde(default)]
        #[ts(optional)]
        open_only: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        limit: Option<usize>,
    },
    /// 新建任务，回复 `Task`。
    CreateTask {
        title: String,
        #[serde(default)]
        #[ts(optional)]
        description: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        role: Option<RoleId>,
        #[serde(default)]
        #[ts(optional)]
        assignee: Option<AgentId>,
        #[serde(default)]
        #[ts(optional)]
        thread_id: Option<ThreadId>,
        #[serde(default)]
        #[ts(optional, type = "number")]
        due_ms: Option<i64>,
        /// 做完要人验收（D-41）。负责人的岗位配了 `approve_completion` 时不给也要。
        #[serde(default)]
        #[ts(optional)]
        needs_approval: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
    },
    /// 改任务的状态、负责人、标题或截止时间，回复 `Task`。等验收的任务（`pending_approval`）只能改成 done（通过）
    /// 或 in_progress（打回），等于在它的验收卡片上选（D-41）。
    UpdateTask {
        task_id: TaskId,
        #[serde(default)]
        #[ts(optional)]
        status: Option<TaskStatus>,
        #[serde(default)]
        #[ts(optional)]
        assignee: Option<AgentId>,
        /// 交回的结论或受阻原因。
        #[serde(default)]
        #[ts(optional)]
        result: Option<String>,
        /// 改标题（D-48）。
        #[serde(default)]
        #[ts(optional)]
        title: Option<String>,
        /// 改截止时间（D-48）。
        #[serde(default)]
        #[ts(optional, type = "number")]
        due_ms: Option<i64>,
        /// 清掉截止时间（D-48）。和 `due_ms` 一起给时报错。
        #[serde(default)]
        #[ts(optional)]
        clear_due: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
    },
    /// 回复 `Approval[]`，新的在前。
    ListApprovals {
        #[serde(default)]
        #[ts(optional)]
        pending_only: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        limit: Option<usize>,
    },
    /// 选定审批卡片的一个选项（从 0 开始），回复 `Approval`。
    ResolveApproval {
        approval_id: ApprovalId,
        choice: u32,
        /// 选的时候附的话。验收卡片打回时是要改什么，写进负责人的对话（D-41）；别的卡片不用它。
        #[serde(default)]
        #[ts(optional)]
        note: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
    },
    /// 回复 `MemoryView`：一个岗位的决策者笔记、岗位记忆摘要、各对话的记忆、人要求的更正。
    GetMemory { role_id: RoleId },
    /// 整体改写决策者笔记或岗位记忆摘要，空文本等于清空这一层。回复 `MemoryView`。
    SaveMemoryText {
        role_id: RoleId,
        layer: MemoryLayer,
        text: String,
    },
    /// 抹掉一个对话在这个岗位下的记忆，下次合并时岗位记忆摘要里来自它的内容会被拿掉。回复 `MemoryView`。
    ForgetThreadMemory { role_id: RoleId, thread_id: ThreadId },
    /// 删一条人要求的更正。回复 `MemoryView`。
    DeleteMemoryNote {
        role_id: RoleId,
        #[ts(type = "number")]
        note_id: i64,
    },
    /// 清空一个岗位的记忆（摘要、各对话的记忆、更正；决策者笔记不动）。回复 `MemoryView`。
    ClearMemory { role_id: RoleId },
    /// 回复 `ThreadId[]`：关掉了记忆的对话。
    ListMemoryOffThreads,
    /// 关掉或重新打开一个对话的记忆。回复 `ThreadId[]`：改完后关掉了记忆的对话。
    SetThreadMemory { thread_id: ThreadId, enabled: bool },
    /// 回复 `ReportInfo[]`：员工工作目录 `reports/` 下的报告，新改的在前。省略 `agent_id` 时列所有员工的。
    ListReports {
        #[serde(default)]
        #[ts(optional)]
        agent_id: Option<AgentId>,
        #[serde(default)]
        #[ts(optional)]
        limit: Option<usize>,
    },
    /// 回复 `ReportText`：读一份报告，`path` 是 `list_reports` 给出的 `reports/<文件名>.md`。
    ReadReport { agent_id: AgentId, path: String },
    /// 回复 `WhoAmI`：这个连接是哪台设备、有什么权限。
    WhoAmI,
    /// 回复 `ReviewLink`：团队上下文审核页的地址，带一次性登录码。只有桌面版的内核有，要“管理”权限
    /// （`docs/ip/desktop.md` 8.3）。人点了“审核”才能要，拿到马上用系统浏览器打开。
    OpenContextReview,
    /// 回复 `DeviceInfo[]`：配对过的设备。以下设备管理的请求都要“管理”权限。
    ListDevices,
    /// 回复 `NewPairing`：生成一个 2 分钟内有效的 6 位配对码。`link_base` 是控制台的地址，给了就附上扫码地址和二维码。
    /// 新配对的设备是“日常”权限。
    CreatePairing {
        name: String,
        #[serde(default)]
        #[ts(optional)]
        link_base: Option<String>,
    },
    /// 回复 `DeviceInfo[]`：改完后的设备列表。
    RenameDevice { device_id: String, name: String },
    /// 回复 `DeviceInfo[]`：改一台设备的权限，它连着的连接下一个请求就按新权限算。
    SetDeviceScope {
        device_id: String,
        scope: crate::devices::Scope,
    },
    /// 回复 `DeviceInfo[]`：吊销一台设备，它的连接立即断开。
    RevokeDevice { device_id: String },
    /// 回复 `NotifySettings`：这台设备的通知设置（共用令牌连上的控制台共用一份）。
    GetNotifySettings,
    /// 改这台设备的通知设置，回复保存后的 `NotifySettings`。
    SetNotifySettings { settings: crate::notify::NotifySettings },
    /// 回复 `VapidKey`：浏览器订阅推送时要的主机公钥。
    PushKey,
    /// 登记这台设备上一个浏览器的推送订阅（`PushSubscription` 的地址和两把钥匙，base64url）。回复 `null`。
    SubscribePush {
        endpoint: String,
        p256dh: String,
        auth: String,
    },
    /// 删掉这台设备的一个推送订阅。回复 `null`。
    UnsubscribePush { endpoint: String },
    /// 页面在不在前台。在前台时不给这台设备推送，页面自己显示；页面每 20 秒报一次。回复 `null`。
    Presence { active: bool },
    /// 新建一个岗位（D-42，要“管理”权限）。字段和 ip.yaml 的岗位一样；校验也一样（模型端点、预算要有价格、
    /// 最多一个协调岗位）。存进数据库，不写回 ip.yaml。回复建好的 `Role`，并推 `org_changed`。
    CreateRole { role: ip_core::Role },
    /// 改一个岗位（D-44，要“管理”权限），ip.yaml 里的也行：给出整个岗位，按 id 整个替换，校验和 `create_role` 一样。
    /// 这个岗位的员工会重启，有人在干活时回错误。回复改完的 `Role`，并推 `org_changed`。
    UpdateRole { role: ip_core::Role },
    /// 删掉一个岗位（D-44，要“管理”权限），ip.yaml 里的也行。还有员工在这个岗位、或配置里别处还指着它时回错误。
    /// 回复 `null`，并推 `org_changed`。
    DeleteRole { role_id: RoleId },
    /// 新建一位员工并启动他（D-42，要“管理”权限）。在线建的员工用默认工作目录，不能指定别的目录；
    /// `tools` 省略时是 true。回复他的 `Agent`，并推 `org_changed`。
    /// 带 `lead` 是给这位组长编一个小兵（D-50）：`role` 要和组长一样；`lifecycle`、`specialty`、`charm_style`、
    /// `charm_tone`、`model` 只有小兵能写。
    CreateAgent {
        agent_id: AgentId,
        role: RoleId,
        name: String,
        #[serde(default)]
        #[ts(optional)]
        tools: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        celestial_style: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        lead: Option<AgentId>,
        #[serde(default)]
        #[ts(optional)]
        lifecycle: Option<Lifecycle>,
        #[serde(default)]
        #[ts(optional)]
        specialty: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        charm_style: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        charm_tone: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        model: Option<String>,
    },
    /// 改一位员工（D-42，要“管理”权限），ip.yaml 里的也行；没给的不改。`celestial_style` 给空字符串是清掉。
    /// 改名字、岗位、工具要重启他，他正在干活时回错误；只改形态不用。回复改完的 `Agent`，并推 `org_changed`。
    /// 小兵（D-50）还能改 `lifecycle`、`specialty`、`model`（要重启）和 `charm_style`、`charm_tone`（不用），
    /// 字符串给空的是清掉。不能改 `lead`。组长麾下还有小兵时不能换岗位。
    UpdateAgent {
        agent_id: AgentId,
        #[serde(default)]
        #[ts(optional)]
        name: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        role: Option<RoleId>,
        #[serde(default)]
        #[ts(optional)]
        tools: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        celestial_style: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        lifecycle: Option<Lifecycle>,
        #[serde(default)]
        #[ts(optional)]
        specialty: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        charm_style: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        charm_tone: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        model: Option<String>,
    },
    /// 删掉一位员工（D-42，要“管理”权限），ip.yaml 里的也行。他正在干活、或路由规则、定时任务、渠道还指着他、
    /// 或麾下还有小兵（D-50）时回错误。
    /// 对话、任务、记忆和工作目录都留着。回复 `null`，并推 `org_changed`。
    DeleteAgent { agent_id: AgentId },
    /// 叫停一位员工手上的工作（`docs/ip/m2-spec.md` D-49）：正在做的这一轮马上停，外部引擎整组进程终止，
    /// 排着还没开始的清掉。员工不停止，之后来的消息照常处理；任务状态不动。手上没活时什么都不做。
    /// 回复 `StopOutcome`（叫停时在做和排着的对话），停下时推 `turn_cancelled`。
    /// `cascade: true` 时麾下小兵一起叫停（D-57），`StopOutcome.sub_agents` 列出他们。
    StopAgent {
        agent_id: AgentId,
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        cascade: Option<bool>,
    },
    /// 暂停一位员工（D-57，日常权限）：手上这一轮马上停下，排着的不清，暂停期间来的消息排着，恢复后接着做，
    /// 停下的那一轮也重新做。`cascade: true` 时麾下小兵一起暂停。只在内存里，重启后都恢复正常。
    /// 回复 `PauseState[]`（他和级联的小兵），状态变了推 `agent_pause_changed`。
    PauseAgent {
        agent_id: AgentId,
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        cascade: Option<bool>,
    },
    /// 恢复暂停的员工（D-57，日常权限），排着的接着做。`cascade: true` 时麾下小兵一起恢复。回复 `PauseState[]`。
    ResumeAgent {
        agent_id: AgentId,
        #[serde(default)]
        #[ts(optional)]
        cascade: Option<bool>,
    },
    /// 回复 `PauseState[]`：暂停着的员工（D-57），按 id 排。连上时拉一次，之后看 `agent_pause_changed`。
    ListPausedAgents,
    /// 回复 `OrbitPin[]`：星图上人固定了轨道的员工，按员工 id 排（`docs/ip/m2-spec.md` D-40）。
    ListOrbitPins,
    /// 一次拖放改动的几位员工（拖进去的和被挤出去的）一起改，回复改完后的 `OrbitPin[]`，
    /// 并以 `orbit_pins_changed` 事件推给所有连接。有一项不对就整批不改。
    SetOrbitPins { changes: Vec<OrbitPinChange> },
    /// 回复 `AgentImportance[]`：人在星图上调过重要度的员工，按员工 id 排（D-47）。
    ListAgentImportance,
    /// 调一位员工的重要度（星球大小），回复改完后的 `AgentImportance[]`，并以 `agent_importance_changed`
    /// 推给所有连接。模型端点满了时按它排队（D-47）。
    SetAgentImportance {
        agent_id: AgentId,
        /// 0.0（最小）到 1.0（最大）。
        importance: f64,
        /// 人调的时间（Unix 毫秒）；省略时用主机收到的时间。
        #[serde(default)]
        #[ts(optional, type = "number")]
        updated_at_ms: Option<i64>,
    },
    /// 复位成没调过（排队时按 0.5 算）。回复和推送同 `set_agent_importance`。
    ClearAgentImportance { agent_id: AgentId },
    /// 回复 `ResourceContention[]`：现在有员工在排队的模型端点（D-47）。之后的变化以 `resource_contention` 事件推送。
    ListResourceContention,
    /// 回复 `SendResult`；员工的回复随后以事件推送。
    Send {
        /// 省略时由路由规则决定。
        #[serde(default)]
        #[ts(optional)]
        agent_id: Option<AgentId>,
        /// 省略时开一个新对话。
        #[serde(default)]
        #[ts(optional)]
        thread_id: Option<ThreadId>,
        /// 带了附件时可以为空。
        text: String,
        /// 先用 `upload_attachment` 传上去的附件（D-51），最多 8 个；有一个找不到就整条不发。
        #[serde(default)]
        #[ts(optional)]
        attachments: Option<Vec<AttachmentId>>,
        /// 发消息的人；登录体系上线前由客户端给出。
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
    },
    /// 上传一个附件（D-51），回复 `Attachment`；之后在 `send` 的 `attachments` 里带上它的 id。
    /// 内容用 base64，最大 8 MiB；类型由主机按内容认。
    UploadAttachment {
        /// 文件名，路径会去掉。
        name: String,
        data_base64: String,
        /// 上传的人；设备连上时换成设备名。
        #[serde(default)]
        #[ts(optional)]
        author: Option<String>,
    },
    /// 回复 `AttachmentData`：附件的说明和内容（D-51）。删掉了的报“附件已删除”（D-61）。
    ReadAttachment { attachment_id: AttachmentId },
    /// 删掉一个附件（D-61，管理权限）：库里只留说明，内容和转出来的文字清空，员工工作目录里放进去的副本也删掉；
    /// 推 `attachment_deleted`。回复 `DeletedAttachment`。删过的再删照样成功。
    DeleteAttachment {
        attachment_id: AttachmentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        author: Option<String>,
    },
    /// 回复 `ModelEndpoint[]`（D-53）：ip.yaml 里配的模型端点和能填的模型，新建 Bot、改岗位的表单从这里挑。
    /// 只读；不带端点地址、读 API key 的环境变量名和 key 本身。管理权限。
    ListModelSlots,
    /// 回复 `NodeInfo[]`（D-68）：总控自己（`local`，排第一）和加入过的节点。没打开总控时是空列表。日常权限也能看。
    ListNodes,
    /// 回复 `NodeInvite`（D-68，管理权限）：生成一个 10 分钟内有效、只能用一次的加入码。
    CreateNodeInvite {
        name: String,
        #[serde(default)]
        #[ts(optional)]
        labels: Option<Vec<String>>,
    },
    /// 回复 `NodeInfo[]`（管理权限）：改名后的节点列表。
    RenameNode { node_id: String, name: String },
    /// 回复 `NodeInfo[]`（管理权限）：整份换掉一个节点的标签。
    SetNodeLabels { node_id: String, labels: Vec<String> },
    /// 回复 `NodeInfo[]`（管理权限）：吊销一个节点，它的连接立即断开，令牌作废。
    RevokeNode { node_id: String },
}

/// `list_model_slots` 的一项：一个模型端点（D-53）。
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ModelEndpoint {
    /// ip.yaml 里 `endpoints` 下的名字，也是模型名斜杠前的部分。
    pub name: String,
    /// 能看图（ip.yaml 的 `images: true`，D-51）。
    pub images: bool,
    /// 同时最多几个请求在跑（ip.yaml 没写时是端点的默认值）；端点不限时不带。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_concurrency: Option<u32>,
    /// 按名字排。
    pub models: Vec<ModelSlotInfo>,
}

/// 端点里能填的一个模型：配了价格的，和岗位、小兵现在用着的（D-53）。
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ModelSlotInfo {
    /// 完整名 `<端点>/<模型>`，岗位的 `model`、小兵的 `model` 照抄这个。
    pub model: String,
    /// 配了价格。设了每日预算的岗位只能用配了价格的模型。
    pub priced: bool,
    /// 拿它做默认或升级模型的岗位，按 id 排。
    pub roles: Vec<RoleId>,
    /// 换成它的小兵，按 id 排。
    pub agents: Vec<AgentId>,
}

/// `delete_attachment` 的回复（D-61）。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct DeletedAttachment {
    pub attachment: Attachment,
    /// 删掉了几份员工工作目录里的副本。
    pub workspace_copies: u32,
}

/// `read_attachment` 的回复。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct AttachmentData {
    pub attachment: Attachment,
    pub data_base64: String,
}

/// `set_orbit_pins` 的一项。
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OrbitPinChange {
    pub agent_id: AgentId,
    /// 0 内环、1 中环、2 外环；为空是取消固定，回到按紧急度自动排轨。
    #[serde(default)]
    #[ts(optional)]
    pub orbit_track: Option<u8>,
    /// 放上去的时间（Unix 毫秒），满环挤人时用来排先后；省略时用主机收到的时间。
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub orbit_pinned_at: Option<i64>,
}

/// 上下文里人能直接改的两层。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MemoryLayer {
    /// 决策者笔记。
    Notes,
    /// 岗位记忆摘要。
    Summary,
}

/// `get_memory` 等请求的回复：一个岗位的记忆全貌。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct MemoryView {
    pub role_id: RoleId,
    /// 这个岗位开没开记忆（`memory.enabled` 和 `memory.roles`）。没开时摘要不进提示词，也不提炼。
    pub enabled: bool,
    pub notes: Option<MemoryText>,
    pub summary: Option<MemoryText>,
    /// 岗位记忆摘要这一版由多少份对话摘要合并而成；人手写的是 0。
    pub summary_from_threads: usize,
    /// 各对话的记忆，最近生成的在前。
    pub threads: Vec<ThreadMemoryView>,
    /// 人要求的更正，旧的在前。
    pub corrections: Vec<CorrectionView>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct MemoryText {
    pub text: String,
    #[ts(type = "number")]
    pub updated_ms: i64,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct ThreadMemoryView {
    pub thread_id: ThreadId,
    pub title: Option<String>,
    pub summary: String,
    #[ts(type = "number")]
    pub generated_ms: i64,
    /// 被员工读过几次。
    pub usage_count: u32,
    #[ts(type = "number | null")]
    pub last_usage_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct CorrectionView {
    #[ts(type = "number")]
    pub note_id: i64,
    pub text: String,
    #[ts(type = "number")]
    pub created_ms: i64,
    pub thread_id: Option<ThreadId>,
    /// 哪次合并用上了它；还没用上是空。
    #[ts(type = "number | null")]
    pub applied_ms: Option<i64>,
}

/// `list_reports` 的一项；定义在运行时里，`reports_changed` 事件也用它（D-52）。
pub use ip_runtime::ReportInfo;

/// `who_am_i` 的回复。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct WhoAmI {
    /// 用设备令牌连上时是这台设备；共用令牌时为空。
    pub device: Option<crate::devices::DeviceInfo>,
    /// 这个连接的权限。共用令牌（或本机不设令牌）是“管理”。
    pub scope: crate::devices::Scope,
}

/// `open_context_review` 的回复。
#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub struct ReviewLink {
    /// 本机地址，里面的登录码只能用一次、60 秒作废。
    pub url: String,
}

/// `read_report` 的回复。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct ReportText {
    pub agent_id: AgentId,
    pub path: String,
    pub text: String,
    #[ts(type = "number")]
    pub modified_ms: i64,
    /// 文件超过 1 MB 时只给前 1 MB。
    pub truncated: bool,
}

/// `list_rules` 的回复。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct RulesView {
    pub spec: RouterSpec,
    /// 规则来自控制台保存（true）还是 ip.yaml（false）。
    pub from_console: bool,
}

/// `send` 的回复。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct SendResult {
    pub message: Message,
    /// 实际接手的员工；路由拿不准、等人决定时为空。
    pub agent_id: Option<AgentId>,
    /// 由路由决定时附上路由结果和理由。
    pub decision: Option<Decision>,
    /// 路由拿不准时新建的审批卡片。
    pub approval_id: Option<ApprovalId>,
}

/// 服务发给客户端的一帧。
#[derive(Clone, Debug, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ServerFrame {
    /// 连上后的第一帧（`docs/ip/m2-spec.md` D-29）。客户端收到它才算连上。
    Hello {
        /// 协议版本号，只有不兼容的改动才加一（服务端 `events.rs` 的 `PROTOCOL_VERSION`，控制台 `client.js` 的 `PROTOCOL`）。
        protocol: u32,
        /// 本次启动的标识。序号每次启动重新编号，重连补发时要和它一起用。
        epoch: String,
        /// 从哪个序号接着推：补发时是客户端给的 `since`，否则是当前最新的序号。
        #[ts(type = "number")]
        seq: u64,
        /// 是否补发了断开期间的事件。为 false 时客户端要重新拉列表。
        resumed: bool,
    },
    /// 对某个请求的回复。`ok` 为 true 时看 `data`，否则看 `error`。
    Reply {
        id: Option<Value>,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        data: Option<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        error: Option<String>,
    },
    /// 运行时事件，推给所有连接。装箱是因为事件远比其他帧大。
    Event {
        /// 事件序号，从 1 起、连续，每次启动重新编号。
        #[ts(type = "number")]
        seq: u64,
        /// 哪个节点的事件（D-68）：总控转来的节点事件才有，总控自己的和单台主机的没有。
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        node: Option<String>,
        event: Box<RuntimeEvent>,
    },
    /// 本连接跳过了 `skipped` 个事件，留着的事件里也补不上；客户端应重新拉取。不知道跳过几个时为 0。
    Lagged {
        #[ts(type = "number")]
        skipped: u64,
    },
    /// 要告诉人的一件事，已按这台设备的通知设置筛过（`docs/ip/m2-spec.md` D-32）。不编号，断开期间的不补发。
    Alert { alert: crate::notify::Alert },
    /// 撤掉这个标签的通知：审批卡在别处处理过了，或者受阻的任务又动起来了。
    Dismiss { tag: String },
    /// 一个节点上线、下线、改名、改标签或被吊销（D-68）。不编号，断开期间的不补发，重连后重新拉 `list_nodes`。
    /// 吊销时 `removed` 为 true。
    NodeChanged {
        node: crate::node_wire::NodeInfo,
        removed: bool,
    },
    /// 这个节点断开期间的事件总控没收全（D-68）：客户端要重新拉这个节点的列表。
    NodeResync { node: String },
    /// 一个在线节点（或总控自己，`node` 是 `local`）的 CPU、内存、磁盘（D-68 第 2 步），约 15 秒一次。
    /// 不编号，断开期间的不补发；`list_nodes` 里带最近一次的值。
    NodeStatus {
        node: String,
        status: crate::host_status::HostStatus,
    },
}

impl ServerFrame {
    pub fn reply(id: Option<Value>, result: Result<Value, String>) -> Self {
        match result {
            Ok(data) => Self::Reply {
                id,
                ok: true,
                data: Some(data),
                error: None,
            },
            Err(error) => Self::Reply {
                id,
                ok: false,
                data: None,
                error: Some(error),
            },
        }
    }

    pub fn to_json(&self) -> String {
        // 只含字符串、数字和 serde_json::Value，序列化不会失败。
        serde_json::to_string(self).unwrap_or_else(|e| format!(r#"{{"type":"error","error":"{e}"}}"#))
    }
}
