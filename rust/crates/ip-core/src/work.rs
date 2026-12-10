//! 任务和审批。
//!
//! 任务是要有人（或数字员工）负责做完的一件事；审批是需要人拍板的一个问题，以决策卡片出现在控制台。
//! 两者都是可变状态，存储里每次变更记一条事件，再更新投影表。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AgentId, ApprovalId, Author, MessageId, RoleId, TaskId, ThreadId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TaskStatus {
    Open,
    InProgress,
    Blocked,
    /// 已完成、等人验收（`needs_approval` 的任务交回 done 时由主机设置，`docs/ip/m2-spec.md` D-41）。
    /// 人通过后变成 done，打回后变成 in_progress。不能直接设成这个状态。
    PendingApproval,
    Done,
    Cancelled,
}

impl TaskStatus {
    pub fn is_closed(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Task {
    pub id: TaskId,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub status: TaskStatus,
    /// 负责的岗位；具体由谁做看 `assignee`。
    pub role: Option<RoleId>,
    pub assignee: Option<AgentId>,
    /// 负责人做这件事的对话。分派时运行时把任务说明写进去并通知负责人。
    pub thread_id: Option<ThreadId>,
    /// 派活的对话。任务完成、受阻或取消时，结果写回这里，派活的员工被叫回来接着做。
    #[serde(default)]
    pub origin_thread_id: Option<ThreadId>,
    /// 负责人交回的结果或受阻原因。
    #[serde(default)]
    pub result: Option<String>,
    /// 委派层级：人或顶层对话派的是 1，员工在执行对话里再往下派加 1。用来挡住无限转派。
    #[serde(default)]
    pub depth: u32,
    pub created_by: Author,
    #[ts(type = "number")]
    pub created_at_ms: i64,
    #[ts(type = "number")]
    pub updated_at_ms: i64,
    #[ts(type = "number | null")]
    pub due_ms: Option<i64>,
    /// 这次进入受阻的时刻（`docs/ip/m2-spec.md` D-48）。主机在任务变成 blocked 时写上，一直受阻就不变，
    /// 解除受阻时清空；改标题、截止时间不影响它。没受阻时协议里不带。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "number", optional)]
    pub blocked_since_ms: Option<i64>,
    /// 做完要人验收：负责人交回 done 时先变成 pending_approval，发一张验收卡片，人通过才结项。
    /// 建任务时人勾上，或负责人的岗位配了 `approve_completion`。是 false 时协议里不带这一项。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub needs_approval: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// 决策卡片上的一个选项。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApprovalOption {
    pub label: String,
    /// 选了会发生什么。
    pub consequence: String,
}

/// 审批因何而起；决定选项被选中后系统做什么。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum ApprovalSubject {
    /// 路由拿不准的一条消息。选项与 `roles` 一一对应，选中后交给该岗位最空闲的员工。
    RouteMessage {
        message_id: MessageId,
        thread_id: ThreadId,
        text: String,
        roles: Vec<RoleId>,
    },
    /// 员工在工作中提的问题。选定后结果写进该对话，并通知这位员工接着做。
    AgentQuestion { agent_id: AgentId, thread_id: ThreadId },
    /// 员工交回了要人验收的任务（D-41）。选项固定：0 通过（任务结项，结果回报派活人），
    /// 1 打回修改（任务退回进行中，叫负责人接着改）。交回的结果在卡片的 `reason` 里。
    TaskCompletion {
        agent_id: AgentId,
        task_id: TaskId,
        /// 负责人做这件事的对话。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        thread_id: Option<ThreadId>,
    },
    /// 员工这一轮要做一件配成“先问人”的操作（`docs/ip/m2-spec.md` D-67）：内置工具、经 `/mcp` 调的组织工具，
    /// 或外部引擎（Claude Code）原本要人批准的操作。这一轮停在那里等人选：
    /// 0 批准（执行这一次），1 拒绝（不执行，员工被告知人拒绝了）。超时没人选按拒绝结掉。
    /// 要做的操作和参数在卡片的 `reason` 里。
    ActionApproval {
        agent_id: AgentId,
        thread_id: ThreadId,
        /// 工具名，内置循环里是员工看到的名字（如 `shell`、`mcp__pay__refund`），Claude Code 里是它自己的（如 `Bash`）。
        tool: String,
    },
    /// 一般问题，选中后只记录结果。
    Question,
}

/// 高危操作审批卡片的两个选项的序号（D-67）。
pub const ACTION_APPROVE: u32 = 0;
pub const ACTION_DENY: u32 = 1;

/// 验收卡片的两个选项的序号。
pub const COMPLETION_APPROVE: u32 = 0;
pub const COMPLETION_REWORK: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export)]
pub enum ApprovalState {
    Pending,
    Resolved {
        choice: u32,
        by: String,
        #[ts(type = "number")]
        at_ms: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Approval {
    pub id: ApprovalId,
    pub question: String,
    pub options: Vec<ApprovalOption>,
    /// 推荐的选项序号。
    pub recommended: Option<u32>,
    /// 推荐理由或背景。
    #[serde(default)]
    pub reason: String,
    pub subject: ApprovalSubject,
    pub state: ApprovalState,
    #[ts(type = "number")]
    pub created_at_ms: i64,
}

impl Approval {
    pub fn is_pending(&self) -> bool {
        matches!(self.state, ApprovalState::Pending)
    }
}

/// 计划里一步的状态（`docs/ip/m2-spec.md` D-45，和开源 Codex 的 `update_plan` 一样）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PlanStepStatus {
    Pending,
    InProgress,
    Completed,
}

/// 员工自报的计划里的一步。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PlanStep {
    /// 这一步做什么，一句话。
    pub step: String,
    pub status: PlanStepStatus,
    /// 员工说这一步要人拍板。是 false 时协议里不带。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub needs_human: bool,
}
