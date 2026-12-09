//! 员工的任务进度和“要人看”的时间点（`docs/ip/progress-design.md`，backlog F-24，`docs/ip/m2-spec.md` D-43）。
//!
//! 第一步只按历史推算：主机记每一轮的步数和用时（`turns` 表），按同岗位做完的任务估还剩几步，
//! 再按每步用时换算成时间。不改提示词，不为估算多调模型；样本不够就留空，不编数。
//!
//! 本岗位的历史不够时，借同类岗位的粗估（F-25，`docs/ip/progress-design.md` 第 7 节）。
//!
//! [`estimate`] 是纯函数，单元测试和 `ip bench progress` 直接喂数据；
//! [`crate::Runtime::progress`] 从存储和内存里取齐数据后调它。

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use ip_core::{
    Agent, AgentId, Approval, ApprovalSubject, Author, PlanStep, PlanStepStatus, Role, RoleId, Task, TaskId,
    TaskStatus, ThreadId,
};
use ip_store::{PlanRecord, TurnRecord, TurnTotals};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// 做完的任务少于这么多个时不估任务进度。
pub const MIN_TASK_SAMPLES: usize = 3;
/// 记下的轮次少于这么多个时不估一轮的进度和每步用时。
pub const MIN_TURN_SAMPLES: usize = 5;
/// 基线看最近多少天做完的任务。
pub const HISTORY_DAYS: i64 = 30;
/// 基线最多看多少个做完的任务、多少轮。
pub const HISTORY_TASKS: usize = 50;
pub const HISTORY_TURNS: usize = 200;
/// 基线算好以后复用多久。
pub const BASELINE_TTL_MS: i64 = 60_000;
/// 最晚时刻用的分位数：本岗位的历史用 80 分位，借来的放宽到 90 分位（F-25）。
pub const LATE_QUANTILE: f64 = 0.8;
pub const BORROWED_LATE_QUANTILE: f64 = 0.9;
/// 没做完时进度最多显示到这里。
pub const MAX_FRACTION: f64 = 0.95;
/// 预测的时间点只列这么远以内的。
pub const HORIZON_MS: i64 = 24 * 3_600_000;
/// 可能性低于这个的预测不列。
pub const MIN_LIKELIHOOD: f64 = 0.2;
/// 任务停着这么久以后才列成“要人看”：一轮刚结束、马上又被叫回来的不算。
pub const STALL_GRACE_MS: i64 = 120_000;
/// 预算按最近这么久的花费速度外推。
pub const SPEND_WINDOW_MS: i64 = 3_600_000;
/// 按计划估时，正在做的那一步已经超过这件事的平均每步用时以后，剩下的时间至少留这么多步（F-27 ①）。
/// 评测里试过半步，快做完时留多了；离线模拟 0 到 0.5 之间差别很小，取 0.25。
pub const PLAN_FLOOR_STEPS: f64 = 0.25;
/// 员工没列计划时，按历史猜“可能会问你”的门槛（F-27 ③）。评测里门槛 0.2 时几乎每个任务都报、多半没问，
/// 所以没计划时只报一半以上会问的。列了计划的任务只看计划里有没有要人拍板的步骤，不按历史猜。
pub const LIKELY_QUESTION_NO_PLAN: f64 = 0.5;

// ---------------------------------------------------------------------------
// 内存里的实时状态

/// 员工正在跑的一轮。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub thread_id: ThreadId,
    pub started_ms: i64,
    /// 内置循环走到第几步（从 1 起）；外部引擎看不到步数，一直是 0。
    pub step: u32,
}

/// 某一刻的实时状态：谁在跑哪一轮、谁的收件箱里排着哪些对话（先来的在前）。
#[derive(Clone, Debug, Default)]
pub struct LiveSnapshot {
    pub running: HashMap<AgentId, Running>,
    pub queued: HashMap<AgentId, Vec<ThreadId>>,
}

/// 员工的实时状态。只在内存里，重启后从空的开始（收件箱也是空的）。
#[derive(Default)]
pub(crate) struct Live {
    inner: Mutex<LiveInner>,
}

#[derive(Default)]
struct LiveInner {
    running: HashMap<AgentId, Running>,
    queued: HashMap<AgentId, VecDeque<ThreadId>>,
}

impl Live {
    fn lock(&self) -> std::sync::MutexGuard<'_, LiveInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 送进收件箱之前调。同一个对话排着时不重复记：员工会把它们合并成一轮。
    pub fn queue(&self, agent: &AgentId, thread: &ThreadId) {
        let mut inner = self.lock();
        let queue = inner.queued.entry(agent.clone()).or_default();
        if !queue.contains(thread) {
            queue.push_back(thread.clone());
        }
    }

    /// 没送进去（员工已停止）：撤掉刚记的。
    pub fn unqueue(&self, agent: &AgentId, thread: &ThreadId) {
        let mut inner = self.lock();
        if let Some(queue) = inner.queued.get_mut(agent) {
            queue.retain(|t| t != thread);
        }
    }

    pub fn start(&self, agent: &AgentId, thread: &ThreadId, now_ms: i64) {
        let mut inner = self.lock();
        if let Some(queue) = inner.queued.get_mut(agent) {
            queue.retain(|t| t != thread);
        }
        inner.running.insert(
            agent.clone(),
            Running {
                thread_id: thread.clone(),
                started_ms: now_ms,
                step: 0,
            },
        );
    }

    pub fn step(&self, agent: &AgentId, step: u32) {
        if let Some(running) = self.lock().running.get_mut(agent) {
            running.step = step;
        }
    }

    /// 一轮结束，返回它最后的样子（失败的轮次从这里取走了几步）。
    pub fn finish(&self, agent: &AgentId) -> Option<Running> {
        self.lock().running.remove(agent)
    }

    pub fn snapshot(&self) -> LiveSnapshot {
        let inner = self.lock();
        LiveSnapshot {
            running: inner.running.clone(),
            queued: inner
                .queued
                .iter()
                .filter(|(_, q)| !q.is_empty())
                .map(|(a, q)| (a.clone(), q.iter().cloned().collect()))
                .collect(),
        }
    }
}

// ---------------------------------------------------------------------------
// 岗位基线

/// 一个做完的任务：总共走了几步，第一次问人时已经走了几步（没问过人为空）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaskSample {
    pub steps: f64,
    pub asked_at: Option<f64>,
}

/// 从一个做完的任务的执行对话算出样本：只算任务建好以后、做完以前开始的轮次。没有轮次时为空（比如人直接改成做完的）。
/// `turns` 是这个对话的轮次，`questions` 是这个对话里员工提问卡片发出的时刻，都按时间排。
pub fn task_sample(created_ms: i64, done_ms: i64, turns: &[TurnRecord], questions: &[i64]) -> Option<TaskSample> {
    let inside: Vec<&TurnRecord> = turns
        .iter()
        .filter(|t| t.started_ms >= created_ms && t.started_ms <= done_ms)
        .collect();
    if inside.is_empty() {
        return None;
    }
    let steps: u32 = inside.iter().map(|t| t.steps).sum();
    // 问人的那一轮整轮算进去：卡片是这一轮里某一步发的，记成这一轮的最后一步，偏晚一点。
    let asked_at = questions.iter().find(|&&q| q >= created_ms && q <= done_ms).map(|&q| {
        inside
            .iter()
            .filter(|t| t.started_ms <= q)
            .map(|t| f64::from(t.steps))
            .sum()
    });
    Some(TaskSample {
        steps: f64::from(steps.max(1)),
        asked_at,
    })
}

/// 估算用到的历史出自哪一层（F-25）。从窄到宽：本岗位、同一种循环同一个模型的岗位、同一种循环的全部岗位。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BaselineSource {
    #[default]
    Role,
    SameModel,
    SameKind,
}

impl BaselineSource {
    /// 借来的（不是本岗位的）：界面标“粗估”，最晚时刻放宽。
    pub fn borrowed(self) -> bool {
        self != Self::Role
    }

    fn late_quantile(self) -> f64 {
        if self.borrowed() {
            BORROWED_LATE_QUANTILE
        } else {
            LATE_QUANTILE
        }
    }
}

/// 两个来源里宽的那个；有一个为空时取另一个。
fn widest(a: Option<BaselineSource>, b: Option<BaselineSource>) -> Option<BaselineSource> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// 一个岗位的历史：做完的任务和最近的轮次。
/// 本岗位的不够时，可以是借来的（[`Baseline::task_layer`]、[`Baseline::turn_layer`] 不是 `Role`）。
#[derive(Clone, Debug, Default)]
pub struct Baseline {
    /// 按总步数从小到大。
    pub tasks: Vec<TaskSample>,
    /// 各轮的步数，从小到大。
    pub turn_steps: Vec<f64>,
    /// 各轮的用时（毫秒），从小到大。
    pub turn_ms: Vec<f64>,
    /// 每步用时（毫秒）：成功的各轮用时加起来 ÷ 步数加起来；轮次不够时为空。
    /// 不用各轮“用时 ÷ 步数”的中位数：写文件这类长步会被中位数漏掉，剩下好几步加起来要多久该按平均算（F-27 ②）。
    pub ms_per_step: Option<f64>,
    /// `tasks` 的总步数，从小到大（和 `tasks` 同序）。
    task_steps: Vec<f64>,
    /// 任务样本、轮次样本各自出自哪一层（F-25）；本岗位的是 `Role`。
    pub task_layer: BaselineSource,
    pub turn_layer: BaselineSource,
    /// 借来时依据里怎么说出处，如“同样用 openai/gpt-6-luna 的岗位”；本岗位的为空。
    pub task_from: String,
    pub turn_from: String,
}

impl Baseline {
    /// `turns` 是这个岗位最近的轮次（成功和失败的都要：走满步数上限的轮次是失败的）。
    pub fn new(mut tasks: Vec<TaskSample>, turns: &[TurnRecord]) -> Self {
        tasks.sort_by(|a, b| a.steps.total_cmp(&b.steps));
        let task_steps = tasks.iter().map(|t| t.steps).collect();
        let mut turn_steps: Vec<f64> = turns.iter().map(|t| f64::from(t.steps)).collect();
        turn_steps.sort_by(f64::total_cmp);
        // 用时和每步用时只看成功的轮次：失败的轮次常常是第一步就报错，用时不代表干活的速度。
        let ok: Vec<&TurnRecord> = turns.iter().filter(|t| t.ok && t.steps > 0).collect();
        let mut turn_ms: Vec<f64> = ok.iter().map(|t| t.active_ms() as f64).collect();
        turn_ms.sort_by(f64::total_cmp);
        let ok_ms: f64 = ok.iter().map(|t| t.active_ms() as f64).sum();
        let ok_steps: f64 = ok.iter().map(|t| f64::from(t.steps)).sum();
        let ms_per_step = (ok.len() >= MIN_TURN_SAMPLES).then(|| (ok_ms / ok_steps).max(1.0));
        Self {
            tasks,
            turn_steps,
            turn_ms,
            ms_per_step,
            task_steps,
            ..Self::default()
        }
    }

    /// 任务样本和轮次样本分开借（F-25）：各自给出样本和出处，两类可以出自不同的层。
    pub fn borrowed(
        tasks: Vec<TaskSample>,
        task_layer: BaselineSource,
        task_from: String,
        turns: &[TurnRecord],
        turn_layer: BaselineSource,
        turn_from: String,
    ) -> Self {
        Self {
            task_layer,
            turn_layer,
            task_from,
            turn_from,
            ..Self::new(tasks, turns)
        }
    }

    pub fn has_tasks(&self) -> bool {
        self.tasks.len() >= MIN_TASK_SAMPLES
    }

    pub fn has_turns(&self) -> bool {
        self.turn_steps.len() >= MIN_TURN_SAMPLES
    }

    /// 一轮的用时（中位数、最晚）；成功的轮次不够时为空。最晚用 80 分位，借来的用 90 分位。
    pub fn turn_duration(&self) -> Option<(f64, f64)> {
        (self.turn_ms.len() >= MIN_TURN_SAMPLES).then(|| {
            (
                quantile(&self.turn_ms, 0.5),
                quantile(&self.turn_ms, self.turn_layer.late_quantile()),
            )
        })
    }

    /// 估一个任务用到的最宽的一层：只估了步数时是任务样本的，也估了时间时两类取宽的。
    fn task_source(&self, timed: bool) -> BaselineSource {
        if timed {
            self.task_layer.max(self.turn_layer)
        } else {
            self.task_layer
        }
    }
}

/// 已经走到 `x` 的情况下还剩多少。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Remaining {
    pub p50: f64,
    /// 最晚：一般是 80 分位，借来的历史是 90 分位。
    pub p80: f64,
    /// 历史上没有比 `x` 更长的：按“再走一点”估，依据里写明。
    pub longer_than_all: bool,
}

/// 只看历史上超过 `x` 的样本，用“样本 − x”的中位数和 80 分位。没有超过的时候，中位数按 `unit`、80 分位按 `x` 的四分之一（至少 `unit`）。
/// `sorted` 从小到大。
pub fn remaining(sorted: &[f64], x: f64, unit: f64) -> Remaining {
    remaining_at(sorted, x, unit, LATE_QUANTILE)
}

/// 同 [`remaining`]，最晚的那个用 `late` 分位（借来的历史用 90 分位）。
pub fn remaining_at(sorted: &[f64], x: f64, unit: f64, late: f64) -> Remaining {
    let longer = &sorted[sorted.partition_point(|v| *v <= x)..];
    if longer.is_empty() {
        return Remaining {
            p50: unit,
            p80: (x * 0.25).max(unit),
            longer_than_all: true,
        };
    }
    Remaining {
        p50: quantile(longer, 0.5) - x,
        p80: quantile(longer, late) - x,
        longer_than_all: false,
    }
}

/// 线性插值的分位数；`sorted` 从小到大、不能为空。
fn quantile(sorted: &[f64], q: f64) -> f64 {
    let last = sorted.len() - 1;
    let pos = q.clamp(0.0, 1.0) * last as f64;
    let lower = pos.floor() as usize;
    let upper = pos.ceil() as usize;
    sorted[lower] + (sorted[upper] - sorted[lower]) * (pos - lower as f64)
}

// ---------------------------------------------------------------------------
// 协议里的类型

/// `list_progress` 的回复。
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ProgressBoard {
    /// 主机算这张表的时刻。App 拿它和自己的时钟对齐，两次拉取之间按预计做完的时刻把进度条往前推。
    #[ts(type = "number")]
    pub now_ms: i64,
    /// 每位员工一项，按员工 id 排。
    pub agents: Vec<AgentProgress>,
    /// 要人看的时间点，按时刻排，同一时刻可能性大的在前。
    pub attention: Vec<AttentionPoint>,
}

/// 一位员工在干什么、手上的事做到哪了。
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct AgentProgress {
    pub agent_id: AgentId,
    pub phase: ProgressPhase,
    /// 头顶进度条显示的那一项：正在做的任务或这一轮；没在做时取排在最前的，或卡住的任务。没事时为空。
    pub headline: Option<Estimate>,
    /// 手上每个没结束的任务。
    pub tasks: Vec<Estimate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProgressPhase {
    Idle,
    /// 收件箱里有事，还没轮到。
    Queued,
    Working,
    /// 在等人回答提问。
    WaitingHuman,
    /// 派出去的子任务还没结束。
    WaitingColleague,
    Blocked,
    /// 没结束、有负责人，但不在做、不在排队、也不在等人或等同事。
    Stalled,
    /// 最近一轮失败了，之后没再成功过。
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EstimateScope {
    /// 一个任务（可能跨好几轮）。
    Task,
    /// 没有挂任务的对话里的这一轮。
    Turn,
}

/// 一项估算。估不出的字段为空，`basis` 写为什么。
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Estimate {
    pub scope: EstimateScope,
    pub thread_id: ThreadId,
    pub task_id: Option<TaskId>,
    /// 任务标题；一轮的是“这一轮”。
    pub title: String,
    pub phase: ProgressPhase,
    /// 任务建好的时刻，或这一轮开始的时刻（还在排队的是现在）。
    #[ts(type = "number")]
    pub started_ms: i64,
    /// 已经走了几步。
    pub steps_done: u32,
    /// 按历史估的总步数（中位数）。
    pub steps_expected: Option<u32>,
    /// 0 到 1，没做完时最多 0.95；估不出时为空，界面画不定长的进度条。
    pub fraction: Option<f64>,
    /// 预计做完的时刻（中位数）。在等人、受阻、停着的不估。
    #[ts(type = "number | null")]
    pub eta_ms: Option<i64>,
    /// 最晚可能做完的时刻（80 分位）。
    #[ts(type = "number | null")]
    pub eta_late_ms: Option<i64>,
    /// 用了几个历史样本；0 表示没估。
    pub samples: u32,
    /// 估算依据，给人看的一句话。
    pub basis: String,
    /// 员工自报的计划（D-45）；岗位没开 `report_plan`、或员工还没列时为空。
    pub plan: Option<Vec<PlanStep>>,
    /// 这是哪条定时任务开的对话（D-48）。运行时不知道定时任务，由服务端按运行记录填上；不是时协议里不带。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub schedule_id: Option<String>,
    /// 用到的历史出自哪一层（F-25）：`same_model`、`same_kind` 是借来的，界面标“粗估”。
    /// 没估出来、或完全按员工自报的计划和这件事自己的速度算的，为空。
    pub baseline: Option<BaselineSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AttentionKind {
    /// 员工在问你，或别的等你决定的卡片。
    Question,
    /// 员工交回了要验收的任务，等你通过或打回（`docs/ip/m2-spec.md` D-41 的验收卡片）。
    Review,
    Blocked,
    Failed,
    Stalled,
    /// 任务没有负责人，或消息等你决定交给谁。
    Unassigned,
    Overdue,
    /// 截止前可能做不完。
    DueRisk,
    /// 快到截止、又估不出做完的时间。
    Due,
    /// 按历史，这类任务走到某一步时常会问人。
    LikelyQuestion,
    /// 员工自报的计划里，某一步要人拍板（D-45）：按这件事的速度估出那一步大约什么时候开始。
    PlannedQuestion,
    /// 人派的任务预计交回结果。
    Result,
    /// 员工在和人的对话里派出去的任务都回来后，汇总回复。
    Reply,
    /// 这一轮可能走满步数上限而中断。
    StepLimit,
    /// 按现在的花费速度，今天的预算会用完。
    Budget,
}

/// 一个要人看的时间点。
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct AttentionPoint {
    pub kind: AttentionKind,
    pub agent_id: Option<AgentId>,
    pub role_id: Option<RoleId>,
    pub task_id: Option<TaskId>,
    /// 点了去哪个对话。
    pub thread_id: Option<ThreadId>,
    /// 预计什么时候要人看；已经发生的是发生的时刻。
    #[ts(type = "number")]
    pub at_ms: i64,
    /// 最晚什么时候（80 分位）；确定的时间点为空。
    #[ts(type = "number | null")]
    pub late_ms: Option<i64>,
    /// 有多大可能真的要人看，0 到 1；已经发生的是 1，按速度外推的为空。
    pub likelihood: Option<f64>,
    /// 给人看的一句话，不含时刻（时刻由界面按本地时区显示）。
    pub text: String,
    /// 用到的历史出自哪一层（F-25），同 [`Estimate::baseline`]。已经发生的、按花费速度外推的、员工自己说的为空。
    pub baseline: Option<BaselineSource>,
}

// ---------------------------------------------------------------------------
// 估算

/// 估算要的全部数据。
pub struct Inputs<'a> {
    pub now_ms: i64,
    /// 一轮最多走几步。
    pub max_steps: u32,
    /// 今天（UTC）结束的时刻；预算到这时清零。
    pub day_end_ms: i64,
    pub agents: &'a [Agent],
    pub roles: &'a HashMap<RoleId, Role>,
    /// 没结束的任务。
    pub tasks: &'a [Task],
    /// 待决定的卡片。
    pub approvals: &'a [Approval],
    /// 没结束的任务里，问过人的执行对话（不论问题答没答）。
    pub asked: &'a HashSet<ThreadId>,
    /// 没结束的任务的执行对话里，已经结束的各轮加起来。
    pub totals: &'a HashMap<ThreadId, TurnTotals>,
    pub live: &'a LiveSnapshot,
    /// 每位员工最近结束的一轮。
    pub last_turns: &'a HashMap<AgentId, TurnRecord>,
    /// 各岗位自己的历史。“可能会问你”“可能走满步数上限”只看这个，不借（F-25）。
    pub baselines: &'a HashMap<RoleId, Arc<Baseline>>,
    /// 自己的历史不够、借了同类岗位的（F-25）。有的岗位估算时用这个。
    pub borrowed: &'a HashMap<RoleId, Arc<Baseline>>,
    /// 各岗位今天已花的美元。
    pub spent_today: &'a HashMap<RoleId, f64>,
    /// 各岗位最近 [`SPEND_WINDOW_MS`] 里结束的轮次花的美元。
    pub spent_recent: &'a HashMap<RoleId, f64>,
    /// 员工自报的计划，按对话（D-45）。
    pub plans: &'a HashMap<ThreadId, PlanRecord>,
}

/// 一个任务算到的结果，委派的父任务要用子任务的。
#[derive(Clone)]
struct TaskEst {
    estimate: Estimate,
    /// 还剩几步的历史样本，算“赶不上截止”的可能性用：开始的时刻、每步用时、剩下的步数。
    residual: Option<Residual>,
    /// 按计划估时间时：在时间轴上开始的时刻、计划里每一步的用时（毫秒）、正在做的那一步已经花的时间（毫秒）。
    plan_pace: Option<PlanPace>,
}

#[derive(Clone, Copy)]
struct PlanPace {
    start_ms: f64,
    ms_per_step: f64,
    current_ms: f64,
}

#[derive(Clone)]
struct Residual {
    start_ms: f64,
    ms_per_step: f64,
    /// 历史上比已走步数长的任务，各自还剩几步。
    left: Vec<f64>,
}

pub fn estimate(input: &Inputs<'_>) -> ProgressBoard {
    let now = input.now_ms;
    let empty = Arc::new(Baseline::default());
    let names: HashMap<&AgentId, &str> = input.agents.iter().map(|a| (&a.id, a.name.as_str())).collect();
    let role_of: HashMap<&AgentId, &RoleId> = input.agents.iter().map(|a| (&a.id, &a.role)).collect();
    // 估算用的：借来的优先（只有本岗位不够时才有借来的）。
    let baseline = |role: Option<&RoleId>| -> Arc<Baseline> {
        role.and_then(|r| input.borrowed.get(r).or_else(|| input.baselines.get(r)))
            .cloned()
            .unwrap_or_else(|| empty.clone())
    };
    // 只看本岗位的：会不会问人、会不会走满步数上限。
    let own = |role: Option<&RoleId>| -> Arc<Baseline> {
        role.and_then(|r| input.baselines.get(r))
            .cloned()
            .unwrap_or_else(|| empty.clone())
    };
    let role_name = |role: Option<&RoleId>| -> String {
        role.map(|r| input.roles.get(r).map_or(r.as_str(), |x| x.display_name()).to_string())
            .unwrap_or_else(|| "这个岗位".to_string())
    };
    let name_of = |a: &AgentId| names.get(a).copied().unwrap_or(a.as_str()).to_string();

    let task_by_thread: HashMap<&ThreadId, &Task> = input
        .tasks
        .iter()
        .filter_map(|t| t.thread_id.as_ref().map(|th| (th, t)))
        .collect();
    let mut children: HashMap<&ThreadId, Vec<&Task>> = HashMap::new();
    let mut tasks_of: HashMap<&AgentId, Vec<&Task>> = HashMap::new();
    for t in input.tasks {
        if let Some(origin) = &t.origin_thread_id {
            children.entry(origin).or_default().push(t);
        }
        if let Some(a) = &t.assignee {
            tasks_of.entry(a).or_default().push(t);
        }
    }
    let mut questions_on: HashSet<&ThreadId> = HashSet::new();
    let mut asking_agents: HashSet<&AgentId> = HashSet::new();
    for a in input.approvals {
        if let ApprovalSubject::AgentQuestion { agent_id, thread_id }
        | ApprovalSubject::ActionApproval {
            agent_id, thread_id, ..
        } = &a.subject
        {
            questions_on.insert(thread_id);
            asking_agents.insert(agent_id);
        }
    }

    let mut attention: Vec<AttentionPoint> = Vec::new();
    let mut by_task: HashMap<TaskId, TaskEst> = HashMap::new();
    // 一轮的估算（没挂任务的对话），按员工记：正在跑的和排着的。
    let mut turn_heads: HashMap<AgentId, Estimate> = HashMap::new();

    // 1. 每位员工按“正在跑的、收件箱里排着的”顺序往后排时间。
    for agent in input.agents {
        let role = &agent.role;
        let base = baseline(Some(role));
        let rname = role_name(Some(role));
        let running = input.live.running.get(&agent.id);
        let mut order: Vec<(&ThreadId, bool)> = Vec::new();
        if let Some(r) = running {
            order.push((&r.thread_id, true));
        }
        if let Some(queue) = input.live.queued.get(&agent.id) {
            for t in queue {
                if running.is_none_or(|r| &r.thread_id != t) {
                    order.push((t, false));
                }
            }
        }
        // 时间轴：中位数和 80 分位各推一条。估不出每步用时就到此为止，后面的都不估时间。
        let mut offset: Option<(f64, f64)> = Some((now as f64, now as f64));
        for (thread, is_running) in order {
            let task = task_by_thread
                .get(thread)
                .copied()
                .filter(|t| t.assignee.as_ref() == Some(&agent.id));
            match task {
                Some(task) => {
                    let live_steps = running.filter(|_| is_running).map(|r| live_steps(r, now, &base));
                    let totals = input.totals.get(thread).copied().unwrap_or_default();
                    let mut est = task_estimate(
                        task,
                        if is_running {
                            ProgressPhase::Working
                        } else {
                            ProgressPhase::Queued
                        },
                        totals,
                        live_steps.unwrap_or(0),
                        &base,
                        &rname,
                        offset,
                    );
                    if let Some(plan) = input.plans.get(thread).filter(|p| p.agent_id == agent.id) {
                        let r = running.filter(|_| is_running);
                        let live_ms = r.map_or(0, |r| (now - r.started_ms).max(0));
                        // 正在做的那一步已经花了多久：从做完上一步（或这一轮开始，取晚的）到现在。
                        // 上一步是在前几轮做完的，前几轮结尾那段算不上，偏少一点。排着的还没开始，算 0。
                        let current_ms = r.map_or(0, |r| {
                            let since = plan.done_ms.unwrap_or(plan.updated_ms).max(r.started_ms);
                            (now - since).clamp(0, live_ms)
                        });
                        apply_plan(
                            &mut est,
                            plan,
                            (totals.active_ms + live_ms) as f64,
                            current_ms as f64,
                            offset,
                        );
                    }
                    // 按计划估的只有预计时刻，没有最晚时刻：后面排着的两条线都从预计时刻接着算。
                    offset = match (offset, est.estimate.eta_ms, est.estimate.eta_late_ms) {
                        (Some(_), Some(e), l) => Some((e as f64, l.unwrap_or(e) as f64)),
                        _ => None,
                    };
                    by_task.insert(task.id.clone(), est);
                }
                None => {
                    let mut est = turn_estimate(thread, running.filter(|_| is_running), now, &base, &rname, offset);
                    // 没挂任务的对话（比如人直接和幕僚长聊）也可能列了计划：只附上给人看，进度和时间照旧按这一轮估。
                    est.plan = input
                        .plans
                        .get(thread)
                        .filter(|p| p.agent_id == agent.id)
                        .map(|p| p.steps.clone());
                    offset = match (offset, est.eta_ms, est.eta_late_ms) {
                        (Some(_), Some(e), Some(l)) => Some((e as f64, l as f64)),
                        _ => None,
                    };
                    if is_running {
                        step_limit(input, agent, running, &own(Some(role)), &mut attention);
                    }
                    turn_heads.entry(agent.id.clone()).or_insert(est);
                }
            }
        }
    }

    // 2. 不在时间轴上的任务：受阻、在等人、等同事、停着。等同事的要先有子任务的结果，按层级从深到浅算。
    let mut rest: Vec<&Task> = input
        .tasks
        .iter()
        .filter(|t| t.assignee.is_some() && !by_task.contains_key(&t.id))
        .collect();
    rest.sort_by(|a, b| b.depth.cmp(&a.depth).then_with(|| a.id.as_str().cmp(b.id.as_str())));
    for task in rest {
        let role = task
            .role
            .as_ref()
            .or_else(|| task.assignee.as_ref().and_then(|a| role_of.get(a).copied()));
        let base = baseline(role);
        let rname = role_name(role);
        let thread = task.thread_id.as_ref();
        let open_children: Vec<&Task> = thread
            .and_then(|th| children.get(th))
            .map(|c| c.iter().copied().filter(|c| !c.status.is_closed()).collect())
            .unwrap_or_default();
        // 员工发了卡片又把任务设成受阻（F-27 ⑤，评测里 20 次问人有 2 次）：有卡片在等人回答时按“在等你”算。
        let phase = if task.status == TaskStatus::PendingApproval || thread.is_some_and(|th| questions_on.contains(th))
        {
            ProgressPhase::WaitingHuman
        } else if task.status == TaskStatus::Blocked {
            ProgressPhase::Blocked
        } else if !open_children.is_empty() {
            ProgressPhase::WaitingColleague
        } else {
            ProgressPhase::Stalled
        };
        let totals = thread.and_then(|th| input.totals.get(th)).copied().unwrap_or_default();
        let mut est = task_estimate(task, phase, totals, 0, &base, &rname, None);
        if task.status == TaskStatus::PendingApproval {
            // 员工这边做完了，进度条走满，等人通过或打回。
            est.estimate.fraction = Some(1.0);
            est.estimate.steps_expected = Some(est.estimate.steps_done);
            est.estimate.basis = "做完了，等你验收".to_string();
        }
        if phase == ProgressPhase::WaitingColleague {
            // 子任务里最晚的做完，再加汇总的一轮。子任务有一个估不出，就不估。
            let mut latest: Option<(i64, i64)> = Some((now, now));
            for c in &open_children {
                latest = match (latest, by_task.get(&c.id)) {
                    // 按计划估的子任务只有预计时刻，最晚的那条线也用它。
                    (Some((e, l)), Some(ce)) => match (ce.estimate.eta_ms, ce.estimate.eta_late_ms) {
                        (Some(ce_e), ce_l) => Some((e.max(ce_e), l.max(ce_l.unwrap_or(ce_e)))),
                        _ => None,
                    },
                    _ => None,
                };
            }
            if let (Some((e, l)), Some((t50, t80))) = (latest, base.turn_duration()) {
                est.estimate.eta_ms = Some(e + t50 as i64);
                est.estimate.eta_late_ms = Some(l + t80 as i64);
                est.estimate.baseline = open_children
                    .iter()
                    .filter_map(|c| by_task.get(&c.id).and_then(|ce| ce.estimate.baseline))
                    .fold(base.turn_layer, BaselineSource::max)
                    .into();
                est.estimate.basis = format!(
                    "等 {} 件子任务做完，再加汇总的一轮（{}一轮的中位用时约 {}）",
                    open_children.len(),
                    rname,
                    duration_text(t50)
                );
            } else {
                est.estimate.basis = format!("等 {} 件子任务做完；子任务有估不出的，先不估", open_children.len());
            }
        }
        // 计划只改进度和依据；不在时间轴上，不按计划估时间。
        if let (Some(th), Some(a)) = (thread, task.assignee.as_ref())
            && let Some(plan) = input.plans.get(th).filter(|p| &p.agent_id == a)
        {
            apply_plan(&mut est, plan, totals.active_ms as f64, 0.0, None);
        }
        by_task.insert(task.id.clone(), est);
    }

    // 3. 每位员工的状态和头顶那一项。
    let mut agents_out = Vec::with_capacity(input.agents.len());
    let mut sorted_agents: Vec<&Agent> = input.agents.iter().collect();
    sorted_agents.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    for agent in sorted_agents {
        let mut tasks: Vec<Estimate> = tasks_of
            .get(&agent.id)
            .map(|list| {
                list.iter()
                    .filter_map(|t| by_task.get(&t.id).map(|e| e.estimate.clone()))
                    .collect()
            })
            .unwrap_or_default();
        tasks.sort_by(|a, b| {
            phase_rank(a.phase)
                .cmp(&phase_rank(b.phase))
                .then(a.started_ms.cmp(&b.started_ms))
        });
        let running = input.live.running.get(&agent.id);
        let first_queued = input
            .live
            .queued
            .get(&agent.id)
            .and_then(|q| q.iter().find(|t| running.is_none_or(|r| &r.thread_id != *t)));
        let estimate_for = |thread: &ThreadId| -> Option<Estimate> {
            task_by_thread
                .get(thread)
                .filter(|t| t.assignee.as_ref() == Some(&agent.id))
                .and_then(|t| by_task.get(&t.id))
                .map(|e| e.estimate.clone())
                .or_else(|| turn_heads.get(&agent.id).filter(|e| &e.thread_id == thread).cloned())
        };
        let last_failed = input.last_turns.get(&agent.id).filter(|t| !t.ok && running.is_none());
        let (phase, headline) = if let Some(r) = running {
            (ProgressPhase::Working, estimate_for(&r.thread_id))
        } else if let Some(q) = first_queued {
            (ProgressPhase::Queued, estimate_for(q))
        } else if let Some(stuck) = tasks.iter().find(|t| t.phase != ProgressPhase::Stalled) {
            (stuck.phase, Some(stuck.clone()))
        } else if asking_agents.contains(&agent.id) {
            (ProgressPhase::WaitingHuman, None)
        } else if last_failed.is_some() {
            (ProgressPhase::Failed, None)
        } else if let Some(stalled) = tasks.first() {
            (ProgressPhase::Stalled, Some(stalled.clone()))
        } else {
            (ProgressPhase::Idle, None)
        };
        agents_out.push(AgentProgress {
            agent_id: agent.id.clone(),
            phase,
            headline,
            tasks,
        });

        // 上一轮失败：挂着任务的失败已经算成受阻（运行时把任务标成受阻），不重复。
        if let Some(t) = last_failed {
            let blocked_task = task_by_thread
                .get(&t.thread_id)
                .is_some_and(|task| task.status == TaskStatus::Blocked);
            if !blocked_task {
                attention.push(AttentionPoint {
                    kind: AttentionKind::Failed,
                    agent_id: Some(agent.id.clone()),
                    role_id: Some(agent.role.clone()),
                    task_id: None,
                    thread_id: Some(t.thread_id.clone()),
                    at_ms: t.finished_ms,
                    late_ms: None,
                    likelihood: Some(1.0),
                    text: format!(
                        "{} 的上一轮失败了{}",
                        agent.name,
                        t.error
                            .as_deref()
                            .map(|e| format!("：{}", short(e, 40)))
                            .unwrap_or_default()
                    ),
                    baseline: None,
                });
            }
        }
    }

    // 4. 要人看的时间点。
    for a in input.approvals {
        let (kind, agent, thread, task_id, text) = match &a.subject {
            ApprovalSubject::AgentQuestion { agent_id, thread_id } => (
                AttentionKind::Question,
                Some(agent_id.clone()),
                Some(thread_id.clone()),
                task_by_thread.get(thread_id).map(|t| t.id.clone()),
                format!("{} 在问你：{}", name_of(agent_id), short(&a.question, 40)),
            ),
            ApprovalSubject::ActionApproval {
                agent_id,
                thread_id,
                tool,
            } => (
                AttentionKind::Question,
                Some(agent_id.clone()),
                Some(thread_id.clone()),
                task_by_thread.get(thread_id).map(|t| t.id.clone()),
                format!("{} 要执行 {}，等你批准", name_of(agent_id), short(tool, 40)),
            ),
            ApprovalSubject::TaskCompletion {
                agent_id,
                task_id,
                thread_id,
            } => {
                let title = input
                    .tasks
                    .iter()
                    .find(|t| &t.id == task_id)
                    .map_or_else(|| short(&a.question, 40), |t| short(&t.title, 24));
                (
                    AttentionKind::Review,
                    Some(agent_id.clone()),
                    thread_id.clone(),
                    Some(task_id.clone()),
                    format!("{} 交回了，等你验收：{title}", name_of(agent_id)),
                )
            }
            ApprovalSubject::RouteMessage { thread_id, .. } => (
                AttentionKind::Unassigned,
                None,
                Some(thread_id.clone()),
                None,
                format!("有一条消息等你决定交给谁：{}", short(&a.question, 40)),
            ),
            ApprovalSubject::Question => (
                AttentionKind::Question,
                None,
                None,
                None,
                format!("等你决定：{}", short(&a.question, 40)),
            ),
        };
        attention.push(AttentionPoint {
            kind,
            role_id: agent.as_ref().and_then(|a| role_of.get(a)).map(|r| (*r).clone()),
            agent_id: agent,
            task_id,
            thread_id: thread,
            at_ms: a.created_at_ms,
            late_ms: None,
            likelihood: Some(1.0),
            text,
            baseline: None,
        });
    }

    for task in input.tasks {
        let title = short(&task.title, 24);
        let point = |kind, at_ms, late_ms, likelihood, text: String| AttentionPoint {
            kind,
            agent_id: task.assignee.clone(),
            role_id: task.role.clone(),
            task_id: Some(task.id.clone()),
            thread_id: task.thread_id.clone().or_else(|| task.origin_thread_id.clone()),
            at_ms,
            late_ms,
            likelihood,
            text,
            baseline: None,
        };
        let Some(assignee) = &task.assignee else {
            attention.push(point(
                AttentionKind::Unassigned,
                task.created_at_ms,
                None,
                Some(1.0),
                format!("任务等你分配：{title}"),
            ));
            continue;
        };
        let who = name_of(assignee);
        let Some(est) = by_task.get(&task.id) else { continue };
        let e = &est.estimate;
        match e.phase {
            ProgressPhase::Blocked => {
                let why = task
                    .result
                    .as_deref()
                    .map(|r| format!("（{}）", short(r, 40)))
                    .unwrap_or_default();
                attention.push(point(
                    AttentionKind::Blocked,
                    task.blocked_since_ms.unwrap_or(task.updated_at_ms),
                    None,
                    Some(1.0),
                    format!("{who} 的任务受阻：{title}{why}"),
                ));
                continue;
            }
            ProgressPhase::Stalled => {
                let last = task.updated_at_ms.max(
                    task.thread_id
                        .as_ref()
                        .and_then(|th| input.totals.get(th))
                        .map_or(0, |t| t.last_finished_ms),
                );
                if now - last >= STALL_GRACE_MS {
                    attention.push(point(
                        AttentionKind::Stalled,
                        last,
                        None,
                        Some(1.0),
                        format!("{who} 的任务停着：{title}（没在做，也没在排队）"),
                    ));
                }
            }
            _ => {}
        }
        if let Some(due) = task.due_ms {
            if due < now {
                attention.push(point(
                    AttentionKind::Overdue,
                    due,
                    None,
                    Some(1.0),
                    format!("{who} 的任务过了截止：{title}"),
                ));
            } else if let Some(eta) = e.eta_ms {
                let late = e.eta_late_ms.unwrap_or(eta);
                let risk = match &est.residual {
                    Some(r) if !r.left.is_empty() => {
                        let after = r
                            .left
                            .iter()
                            .filter(|left| r.start_ms + **left * r.ms_per_step > due as f64)
                            .count();
                        Some(after as f64 / r.left.len() as f64)
                    }
                    // 走得比以往都长，或者是按子任务推出来的：只能拿估计比一比。
                    _ => (late > due).then_some(if eta > due { 1.0 } else { 0.5 }),
                };
                if let Some(p) = risk.filter(|p| *p >= MIN_LIKELIHOOD) {
                    let mut due_risk = point(
                        AttentionKind::DueRisk,
                        now,
                        None,
                        Some(round2(p)),
                        format!("{who} 的任务可能赶不上截止：{title}"),
                    );
                    due_risk.baseline = e.baseline;
                    attention.push(due_risk);
                }
            } else if due - now <= HORIZON_MS && e.phase != ProgressPhase::Blocked {
                attention.push(point(
                    AttentionKind::Due,
                    due,
                    None,
                    Some(1.0),
                    format!("{who} 的任务快到截止：{title}"),
                ));
            }
        }
        // 计划里要人拍板的那一步（D-45）：员工自己说的，按这件事的速度估出那一步大约什么时候开始。
        // 列了这样的步骤，就不再按历史猜这个任务会不会问人。
        let planned_ask = e.plan.as_ref().and_then(|steps| {
            steps
                .iter()
                .position(|s| s.needs_human && s.status != PlanStepStatus::Completed)
                .map(|i| (steps, i))
        });
        if let Some((steps, i)) = planned_ask
            && matches!(e.phase, ProgressPhase::Working | ProgressPhase::Queued)
            && !task.thread_id.as_ref().is_some_and(|th| questions_on.contains(th))
        {
            let at = if steps[i].status == PlanStepStatus::InProgress {
                Some(now)
            } else {
                // 它前面还没做完的步骤各算一步，正在做的那一步已经花的时间扣掉（和 apply_plan 估做完的时刻一样）。
                let before = steps[..i]
                    .iter()
                    .filter(|s| s.status != PlanStepStatus::Completed)
                    .count() as f64;
                est.plan_pace
                    .map(|p| (p.start_ms + (before * p.ms_per_step - p.current_ms).max(0.0)) as i64)
            };
            if let Some(at) = at {
                let mut planned = point(
                    AttentionKind::PlannedQuestion,
                    at,
                    None,
                    None,
                    format!(
                        "{who} 计划在第 {} 步“{}”要你拍板：{title}",
                        i + 1,
                        short(&steps[i].step, 24)
                    ),
                );
                // 时刻是按历史推的（第一步还没做完）时，标上历史出自哪一层；按这件事自己的速度推的为空。
                planned.baseline = if steps[i].status == PlanStepStatus::InProgress {
                    None
                } else {
                    e.baseline
                };
                attention.push(planned);
            }
        }
        // 可能会问你：这个任务还没问过人，按历史上比它走得长的任务里、走过这一步以后还问过人的比例。
        // 员工列了计划、计划里又没有要人拍板的步骤时不猜（F-27 ③）；没列计划时门槛提高到一半。
        if planned_ask.is_none()
            && e.plan.is_none()
            && matches!(e.phase, ProgressPhase::Working | ProgressPhase::Queued)
            && !task.thread_id.as_ref().is_some_and(|th| input.asked.contains(th))
        {
            // 只看本岗位的历史，不借（F-25）：会不会问人和岗位职责关系很大。
            let role = task.role.as_ref().or_else(|| role_of.get(assignee).copied());
            let base = own(role);
            if let (true, Some(msps), Some(r)) = (base.has_tasks(), base.ms_per_step, &est.residual) {
                let s = f64::from(e.steps_done);
                let longer: Vec<&TaskSample> = base.tasks.iter().filter(|t| t.steps > s).collect();
                let mut ask_steps: Vec<f64> = longer.iter().filter_map(|t| t.asked_at.filter(|a| *a > s)).collect();
                if !longer.is_empty() && !ask_steps.is_empty() {
                    let p = ask_steps.len() as f64 / longer.len() as f64;
                    if p >= LIKELY_QUESTION_NO_PLAN {
                        ask_steps.sort_by(f64::total_cmp);
                        let at = r.start_ms + (quantile(&ask_steps, 0.5) - s) * msps;
                        let late = r.start_ms + (quantile(&ask_steps, 0.8) - s) * msps;
                        let mut likely = point(
                            AttentionKind::LikelyQuestion,
                            at as i64,
                            Some(late as i64),
                            Some(round2(p)),
                            format!(
                                "{who} 可能会问你：{title}（{} 以往 {}/{} 次走到这一步之后问过人，多在第 {} 步前后）",
                                role_name(role),
                                ask_steps.len(),
                                longer.len(),
                                quantile(&ask_steps, 0.5).round()
                            ),
                        );
                        likely.baseline = Some(BaselineSource::Role);
                        attention.push(likely);
                    }
                }
            }
        }
        // 交回结果：人派的任务，和做完要人验收的任务（谁派的都一样）。
        // 员工派、不用验收的回到派活的员工那里，由下面的“汇总回复”算。
        if (matches!(task.created_by, Author::Human { .. }) || task.needs_approval)
            && let Some(eta) = e.eta_ms
        {
            let mut result = point(
                AttentionKind::Result,
                eta,
                e.eta_late_ms,
                Some(1.0),
                if task.needs_approval {
                    format!("{who} 交回结果，等你验收：{title}")
                } else {
                    format!("{who} 交回结果：{title}")
                },
            );
            result.baseline = e.baseline;
            attention.push(result);
        }
    }

    // 汇总回复：员工在不是任务的对话里（多半是和人聊）派出去的任务，都回来以后再汇总一轮。
    let mut origins: Vec<(&ThreadId, &Vec<&Task>)> = children
        .iter()
        .map(|(origin, list)| (*origin, list))
        .filter(|(origin, _)| !task_by_thread.contains_key(origin))
        .collect();
    origins.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    for (origin, list) in origins {
        let open: Vec<&&Task> = list.iter().filter(|t| !t.status.is_closed()).collect();
        let Some(Author::Agent { agent_id: boss }) = open.first().map(|t| &t.created_by) else {
            continue;
        };
        if open
            .iter()
            .any(|t| !matches!(&t.created_by, Author::Agent { agent_id } if agent_id == boss))
        {
            continue;
        }
        let mut latest = (now, now);
        let mut known = true;
        let mut source = None;
        for t in &open {
            match by_task.get(&t.id).and_then(|e| {
                source = widest(source, e.estimate.baseline);
                e.estimate
                    .eta_ms
                    .map(|eta| (eta, e.estimate.eta_late_ms.unwrap_or(eta)))
            }) {
                Some((e, l)) => latest = (latest.0.max(e), latest.1.max(l)),
                None => known = false,
            }
        }
        let boss_role = role_of.get(boss).copied();
        let boss_base = baseline(boss_role);
        let Some((t50, t80)) = boss_base.turn_duration() else {
            continue;
        };
        if !known {
            continue;
        }
        attention.push(AttentionPoint {
            kind: AttentionKind::Reply,
            agent_id: Some(boss.clone()),
            role_id: boss_role.cloned(),
            task_id: None,
            thread_id: Some(origin.clone()),
            at_ms: latest.0 + t50 as i64,
            late_ms: Some(latest.1 + t80 as i64),
            likelihood: Some(1.0),
            text: format!("{} 收齐 {} 件子任务的结果后回复你", name_of(boss), open.len()),
            baseline: widest(source, Some(boss_base.turn_layer)),
        });
    }

    budget(input, &mut attention);

    attention.retain(|p| p.at_ms <= now + HORIZON_MS);
    attention.sort_by(|a, b| {
        a.at_ms
            .cmp(&b.at_ms)
            .then_with(|| b.likelihood.unwrap_or(0.0).total_cmp(&a.likelihood.unwrap_or(0.0)))
            .then_with(|| a.text.cmp(&b.text))
    });
    ProgressBoard {
        now_ms: now,
        agents: agents_out,
        attention,
    }
}

/// 正在跑的这一轮已经走完几步：内置循环是当前步之前的；外部引擎看不到步数，按用时和每步用时折算。
fn live_steps(r: &Running, now: i64, base: &Baseline) -> u32 {
    if r.step > 0 {
        return r.step - 1;
    }
    match base.ms_per_step {
        Some(msps) => ((now - r.started_ms).max(0) as f64 / msps).floor() as u32,
        None => 0,
    }
}

#[allow(clippy::too_many_arguments)]
fn task_estimate(
    task: &Task,
    phase: ProgressPhase,
    totals: TurnTotals,
    live: u32,
    base: &Baseline,
    role_name: &str,
    start: Option<(f64, f64)>,
) -> TaskEst {
    let steps_done = totals.steps.saturating_add(live);
    let s = f64::from(steps_done);
    let mut estimate = Estimate {
        scope: EstimateScope::Task,
        thread_id: task.thread_id.clone().unwrap_or_else(|| ThreadId::from("")),
        task_id: Some(task.id.clone()),
        title: task.title.clone(),
        phase,
        started_ms: task.created_at_ms,
        steps_done,
        steps_expected: None,
        fraction: None,
        eta_ms: None,
        eta_late_ms: None,
        samples: 0,
        basis: format!("{role_name}和主机上同类岗位做完的任务都还不到 {MIN_TASK_SAMPLES} 个，先不估"),
        plan: None,
        schedule_id: None,
        baseline: None,
    };
    if !base.has_tasks() {
        return TaskEst {
            estimate,
            residual: None,
            plan_pace: None,
        };
    }
    // 最晚时刻：任务步数或每步用时有一样是借来的，就放宽到 90 分位（F-25）。
    let late_q = base
        .task_source(start.is_some() && base.ms_per_step.is_some())
        .late_quantile();
    let rem = remaining_at(&base.task_steps, s, 1.0, late_q);
    estimate.samples = base.tasks.len() as u32;
    estimate.steps_expected = Some((s + rem.p50).round() as u32);
    estimate.fraction = Some(round2((s / (s + rem.p50)).min(MAX_FRACTION)));
    let median = quantile(&base.task_steps, 0.5).round();
    let mut basis = if base.task_layer.borrowed() {
        format!(
            "{role_name}做完的任务还不到 {MIN_TASK_SAMPLES} 个，借{}最近 {} 个粗估：中位数 {median} 步",
            base.task_from,
            base.tasks.len()
        )
    } else {
        format!(
            "按{role_name}最近 {} 个做完的任务：中位数 {median} 步",
            base.tasks.len()
        )
    };
    estimate.baseline = Some(base.task_layer);
    let mut residual = None;
    match (base.ms_per_step, start) {
        (Some(msps), Some((s50, s80))) => {
            // 每步用时和任务步数出自同一层时接着写；不同层时写明每步用时是按谁的几轮算的。
            if base.turn_layer == base.task_layer {
                basis.push_str(&format!("，每步约 {}", duration_text(msps)));
            } else if base.turn_layer.borrowed() {
                basis.push_str(&format!(
                    "；每步约 {}（借{}最近 {} 轮）",
                    duration_text(msps),
                    base.turn_from,
                    base.turn_steps.len()
                ));
            } else {
                basis.push_str(&format!(
                    "；每步约 {}（按{role_name}最近 {} 轮）",
                    duration_text(msps),
                    base.turn_steps.len()
                ));
            }
            estimate.baseline = Some(base.task_source(true));
            estimate.eta_ms = Some((s50 + rem.p50 * msps) as i64);
            estimate.eta_late_ms = Some((s80 + rem.p80 * msps).max(s50 + rem.p50 * msps) as i64);
            residual = Some(Residual {
                start_ms: s50,
                ms_per_step: msps,
                left: base.task_steps.iter().filter(|v| **v > s).map(|v| v - s).collect(),
            });
        }
        (None, _) => basis.push_str(&format!(
            "；{role_name}和主机上同类岗位成功的轮次都还不到 {MIN_TURN_SAMPLES} 个，估不出时间"
        )),
        // 不在时间轴上（在等人、受阻、停着）：时间取决于人什么时候回，不估。
        (Some(_), None) => {}
    }
    if rem.longer_than_all {
        basis.push_str("；已经比以往都长");
    }
    estimate.basis = basis;
    TaskEst {
        estimate,
        residual,
        plan_pace: None,
    }
}

/// 员工自报的计划改写一项任务的估算（D-45）。进度按“做完几步 / 一共几步”，正在做的那一步算半步，没做完时最多 95%。
/// 在时间轴上、且至少做完了一步时，时间按这件事自己的速度（F-27 ①）：每步用时 = 做完最后一步那一刻的干活时间 ÷ 做完的步数，
/// 剩下的（正在做的那步也算一整步）乘每步用时，再扣掉正在做的那一步已经花的时间；扣过头了至少留 [`PLAN_FLOOR_STEPS`] 步。
/// 只有这一个点估计，不给最晚时刻。第一步还没做完、或不在时间轴上时，时间照旧（按历史、按子任务，或不估）。
/// [active_ms] 是这件事到现在干活的时间（各轮用时之和，加上正在跑的这一轮），[current_ms] 是其中正在做的那一步花的。
fn apply_plan(est: &mut TaskEst, plan: &PlanRecord, active_ms: f64, current_ms: f64, start: Option<(f64, f64)>) {
    let steps = &plan.steps;
    if steps.is_empty() {
        return;
    }
    let total = steps.len() as f64;
    let done = steps.iter().filter(|s| s.status == PlanStepStatus::Completed).count();
    let current = steps.iter().find(|s| s.status == PlanStepStatus::InProgress);
    let half = if current.is_some() { 0.5 } else { 0.0 };
    let e = &mut est.estimate;
    e.plan = Some(steps.clone());
    e.fraction = Some(round2(((done as f64 + half) / total).min(MAX_FRACTION)));
    let mut basis = format!("按员工自报的计划：做完 {done}/{} 步", steps.len());
    if let Some(c) = current {
        basis.push_str(&format!("，正在做“{}”", c.step));
    }
    match start {
        Some((s50, _)) if done > 0 => {
            let current_ms = current_ms.clamp(0.0, active_ms);
            let pace = ((active_ms - current_ms) / done as f64).max(1.0);
            let todo = total - done as f64;
            let left_ms = if todo > 0.0 {
                (todo * pace - current_ms).max(PLAN_FLOOR_STEPS * pace)
            } else {
                0.0
            };
            e.eta_ms = Some((s50 + left_ms) as i64);
            e.eta_late_ms = None;
            // 完全按这件事自己的速度，没用历史。
            e.baseline = None;
            est.residual = None;
            est.plan_pace = Some(PlanPace {
                start_ms: s50,
                ms_per_step: pace,
                current_ms,
            });
            basis.push_str(&format!("；按这件事前 {done} 步的速度，每步约 {}", duration_text(pace)));
        }
        Some((s50, _)) => {
            // 第一步还没做完：时间沿用原来的估法；要人拍板的那一步按平均分摊估（每一步，包括正在做的，各占一份）。
            let left = total;
            if let Some(eta) = e.eta_ms {
                est.plan_pace = Some(PlanPace {
                    start_ms: s50,
                    ms_per_step: (eta as f64 - s50).max(0.0) / left,
                    current_ms: 0.0,
                });
            }
            basis.push_str("；第一步还没做完，时间");
            basis.push_str(if e.eta_ms.is_some() {
                "照以往的任务估"
            } else {
                "还估不出"
            });
        }
        None => {}
    }
    if start.is_none() || done == 0 {
        // 原来的依据接在后面（按历史、等子任务、或为什么不估）。
        basis.push('。');
        basis.push_str(&e.basis);
    }
    e.basis = basis;
}

fn turn_estimate(
    thread: &ThreadId,
    running: Option<&Running>,
    now: i64,
    base: &Baseline,
    role_name: &str,
    start: Option<(f64, f64)>,
) -> Estimate {
    let started_ms = running.map_or(now, |r| r.started_ms);
    let mut estimate = Estimate {
        scope: EstimateScope::Turn,
        thread_id: thread.clone(),
        task_id: None,
        title: "这一轮".to_string(),
        phase: if running.is_some() {
            ProgressPhase::Working
        } else {
            ProgressPhase::Queued
        },
        started_ms,
        steps_done: 0,
        steps_expected: None,
        fraction: None,
        eta_ms: None,
        eta_late_ms: None,
        samples: 0,
        basis: format!("{role_name}和主机上同类岗位记下的轮次都还不到 {MIN_TURN_SAMPLES} 个，先不估"),
        plan: None,
        schedule_id: None,
        baseline: None,
    };
    let (Some(msps), true) = (base.ms_per_step, base.has_turns()) else {
        return estimate;
    };
    estimate.samples = base.turn_steps.len() as u32;
    let s = running.map_or(0, |r| live_steps(r, now, base));
    estimate.steps_done = s;
    let x = f64::from(s);
    let rem = remaining_at(&base.turn_steps, x, 1.0, base.turn_layer.late_quantile());
    estimate.steps_expected = Some((x + rem.p50).round() as u32);
    estimate.fraction = Some(round2((x / (x + rem.p50)).min(MAX_FRACTION)));
    estimate.baseline = Some(base.turn_layer);
    if let Some((s50, s80)) = start {
        estimate.eta_ms = Some((s50 + rem.p50 * msps) as i64);
        estimate.eta_late_ms = Some((s80 + rem.p80 * msps).max(s50 + rem.p50 * msps) as i64);
    }
    let source = if base.turn_layer.borrowed() {
        format!(
            "{role_name}记下的轮次还不到 {MIN_TURN_SAMPLES} 个，借{}最近 {} 轮粗估",
            base.turn_from,
            base.turn_steps.len()
        )
    } else {
        format!("按{role_name}最近 {} 轮", base.turn_steps.len())
    };
    estimate.basis = format!(
        "{source}：中位数 {} 步，每步约 {}{}",
        quantile(&base.turn_steps, 0.5).round(),
        duration_text(msps),
        if rem.longer_than_all {
            "；这一轮已经比以往都长"
        } else {
            ""
        }
    );
    estimate
}

/// 正在跑的这一轮可能走满步数上限：按历史上比它长的轮次里、走满上限的比例。没有历史时，只在离上限 2 步以内时列。
fn step_limit(
    input: &Inputs<'_>,
    agent: &Agent,
    running: Option<&Running>,
    base: &Baseline,
    out: &mut Vec<AttentionPoint>,
) {
    let Some(r) = running.filter(|r| r.step > 0) else {
        return;
    };
    let max = f64::from(input.max_steps.max(1));
    let s = f64::from(r.step.saturating_sub(1));
    let left = (max - s).max(0.0);
    let likelihood = if base.has_turns() {
        let longer: Vec<&f64> = base.turn_steps.iter().filter(|v| **v > s).collect();
        if longer.is_empty() {
            return;
        }
        let hit = longer.iter().filter(|v| ***v >= max).count();
        Some(hit as f64 / longer.len() as f64)
    } else if left <= 2.0 {
        None
    } else {
        return;
    };
    if likelihood.is_some_and(|p| p < MIN_LIKELIHOOD) {
        return;
    }
    let at = input.now_ms + base.ms_per_step.map_or(0.0, |m| left * m) as i64;
    out.push(AttentionPoint {
        kind: AttentionKind::StepLimit,
        agent_id: Some(agent.id.clone()),
        role_id: Some(agent.role.clone()),
        task_id: None,
        thread_id: Some(r.thread_id.clone()),
        at_ms: at,
        late_ms: None,
        likelihood: likelihood.map(round2),
        text: format!(
            "{} 这一轮可能走满 {} 步上限而中断（已走 {} 步）",
            agent.name, input.max_steps, s
        ),
        // 只用本岗位的历史；没有历史、离上限 2 步以内才列的不算用了历史。
        baseline: likelihood.map(|_| BaselineSource::Role),
    });
}

/// 预算：已经用完的现在就要看；没用完的按最近一小时的花费速度外推，今天（UTC）之内会用完的才列。
fn budget(input: &Inputs<'_>, out: &mut Vec<AttentionPoint>) {
    let mut roles: Vec<&Role> = input.roles.values().collect();
    roles.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    for role in roles {
        let Some(limit) = role.budget_per_day_usd.filter(|b| *b > 0.0) else {
            continue;
        };
        let spent = input.spent_today.get(&role.id).copied().unwrap_or(0.0);
        let members: Vec<&Agent> = input.agents.iter().filter(|a| a.role == role.id).collect();
        let busy = members.iter().any(|a| {
            input.live.running.contains_key(&a.id) || input.live.queued.get(&a.id).is_some_and(|q| !q.is_empty())
        });
        let point = |at_ms, likelihood, text| AttentionPoint {
            kind: AttentionKind::Budget,
            agent_id: None,
            role_id: Some(role.id.clone()),
            task_id: None,
            thread_id: None,
            at_ms,
            late_ms: None,
            likelihood,
            text,
            baseline: None,
        };
        if spent >= limit {
            if !members.is_empty() {
                out.push(point(
                    input.now_ms,
                    Some(1.0),
                    format!(
                        "{}今天的预算 ${limit} 用完了，这个岗位的员工会停下",
                        role.display_name()
                    ),
                ));
            }
            continue;
        }
        let recent = input.spent_recent.get(&role.id).copied().unwrap_or(0.0);
        if !busy || recent <= 0.0 {
            continue;
        }
        let per_ms = recent / SPEND_WINDOW_MS as f64;
        let at = input.now_ms + ((limit - spent) / per_ms) as i64;
        if at < input.day_end_ms {
            out.push(point(
                at,
                None,
                format!(
                    "按最近一小时的花费速度，{}今天的预算 ${limit} 会用完（已花 ${:.2}），之后这个岗位的员工会停下",
                    role.display_name(),
                    spent
                ),
            ));
        }
    }
}

fn phase_rank(phase: ProgressPhase) -> u8 {
    match phase {
        ProgressPhase::Working => 0,
        ProgressPhase::Queued => 1,
        ProgressPhase::WaitingHuman => 2,
        ProgressPhase::Blocked => 3,
        ProgressPhase::Failed => 4,
        ProgressPhase::WaitingColleague => 5,
        ProgressPhase::Stalled => 6,
        ProgressPhase::Idle => 7,
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn short(s: &str, max: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        one
    } else {
        format!("{}…", one.chars().take(max).collect::<String>())
    }
}

/// “约 6 秒”“约 3 分钟”“约 1.5 小时”。
fn duration_text(ms: f64) -> String {
    let secs = ms / 1000.0;
    if secs < 90.0 {
        format!("{} 秒", secs.round().max(1.0))
    } else if secs < 5400.0 {
        format!("{} 分钟", (secs / 60.0).round())
    } else {
        format!("{:.1} 小时", secs / 3600.0)
    }
}

// ---------------------------------------------------------------------------
// 从存储和内存里取数据

/// 一次最多看多少个没结束的任务、多少张待决定的卡片。
const OPEN_TASKS: usize = 500;
const OPEN_APPROVALS: usize = 200;
const DAY_MS: i64 = 86_400_000;

impl crate::Runtime {
    /// 此刻谁在跑哪一轮、谁的收件箱里排着哪些对话。
    pub fn live_snapshot(&self) -> LiveSnapshot {
        self.shared.live.snapshot()
    }

    /// 估一张进度表（`list_progress`）。`now_ms` 由调用方给，测试里可以拨快时间。
    pub async fn progress(&self, now_ms: i64) -> Result<ProgressBoard, crate::RuntimeError> {
        let shared = &self.shared;
        let store = &shared.store;
        let agents = self.agents();
        let roles: HashMap<RoleId, Role> = shared.directory.read().unwrap_or_else(|p| p.into_inner()).roles.clone();
        let tasks = store.tasks(true, OPEN_TASKS).await?;
        let approvals = store.approvals(true, OPEN_APPROVALS).await?;
        let threads: Vec<ThreadId> = tasks.iter().filter_map(|t| t.thread_id.clone()).collect();
        let totals = store.turn_totals(&threads).await?;
        let asked: HashSet<ThreadId> = store
            .question_times(&threads)
            .await?
            .into_iter()
            .map(|(thread, _)| thread)
            .collect();
        let live = shared.live.snapshot();
        let ids: Vec<AgentId> = agents.iter().map(|a| a.id.clone()).collect();
        let last_turns: HashMap<AgentId, TurnRecord> = store
            .last_turns(&ids)
            .await?
            .into_iter()
            .map(|t| (t.agent_id.clone(), t))
            .collect();
        let wanted: HashSet<&RoleId> = agents.iter().map(|a| &a.role).collect();
        let mut baselines = HashMap::with_capacity(wanted.len());
        let mut short: Vec<RoleId> = Vec::new();
        for role in wanted {
            let own = self.history(role, now_ms).await?.baseline.clone();
            if !own.has_tasks() || !own.has_turns() || own.ms_per_step.is_none() {
                short.push(role.clone());
            }
            baselines.insert(role.clone(), own);
        }
        // 本岗位不够的，借同类岗位的（F-25）。
        let mut borrowed = HashMap::new();
        if !short.is_empty() {
            let kinds = role_kinds(&agents);
            for role in short {
                if let Some(b) = self.borrow(&role, &roles, &kinds, now_ms).await? {
                    borrowed.insert(role, Arc::new(b));
                }
            }
        }
        let spent_today = shared.ledger.today(store).await?.spent;
        let spent_recent = store.turn_cost_since(now_ms - SPEND_WINDOW_MS).await?;
        // 计划：没结束的任务的执行对话，加上正在跑、排着的对话（没挂任务的也可能列了计划）。
        let mut plan_threads: Vec<ThreadId> = threads.clone();
        plan_threads.extend(live.running.values().map(|r| r.thread_id.clone()));
        plan_threads.extend(live.queued.values().flatten().cloned());
        plan_threads.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        plan_threads.dedup();
        let plans = store.plans_for_threads(&plan_threads).await?;
        Ok(estimate(&Inputs {
            now_ms,
            max_steps: shared.config.max_steps.max(1),
            day_end_ms: (now_ms.div_euclid(DAY_MS) + 1) * DAY_MS,
            agents: &agents,
            roles: &roles,
            tasks: &tasks,
            approvals: &approvals,
            asked: &asked,
            totals: &totals,
            live: &live,
            last_turns: &last_turns,
            baselines: &baselines,
            borrowed: &borrowed,
            spent_today: &spent_today,
            spent_recent: &spent_recent,
            plans: &plans,
        }))
    }

    /// 这个岗位的历史（样本和算好的基线）；[`BASELINE_TTL_MS`] 内复用上次取的。有任务做完时缓存整个清掉（F-27 ④）。
    async fn history(&self, role: &RoleId, now_ms: i64) -> Result<Arc<RoleHistory>, crate::RuntimeError> {
        let shared = &self.shared;
        {
            let cache = shared.baselines.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((at, h)) = cache.get(role)
                && now_ms >= *at
                && now_ms - at < BASELINE_TTL_MS
            {
                return Ok(h.clone());
            }
        }
        let store = &shared.store;
        let done = store
            .done_tasks(role, now_ms - HISTORY_DAYS * DAY_MS, HISTORY_TASKS)
            .await?;
        let threads: Vec<ThreadId> = done.iter().filter_map(|t| t.thread_id.clone()).collect();
        let mut turns: HashMap<ThreadId, Vec<TurnRecord>> = HashMap::new();
        for t in store.turns_in_threads(&threads).await? {
            turns.entry(t.thread_id.clone()).or_default().push(t);
        }
        let mut questions: HashMap<ThreadId, Vec<i64>> = HashMap::new();
        for (thread, at) in store.question_times(&threads).await? {
            questions.entry(thread).or_default().push(at);
        }
        let samples: Vec<TaskSample> = done
            .iter()
            .filter_map(|t| {
                let thread = t.thread_id.as_ref()?;
                task_sample(
                    t.created_at_ms,
                    t.updated_at_ms,
                    turns.get(thread).map_or(&[][..], Vec::as_slice),
                    questions.get(thread).map_or(&[][..], Vec::as_slice),
                )
            })
            .collect();
        let recent = store.recent_turns(role, false, HISTORY_TURNS).await?;
        let history = Arc::new(RoleHistory::new(samples, recent));
        shared
            .baselines
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(role.clone(), (now_ms, history.clone()));
        Ok(history)
    }

    /// 本岗位的历史不够时，借同类岗位的（F-25）。分层和规则见 [`borrow_groups`]；两类样本各从自己第一个够用的层里取。
    /// 本岗位的已经够了的那一类照旧用本岗位的。哪一类都借不到时为空（照旧用本岗位的、不估）。
    async fn borrow(
        &self,
        role: &RoleId,
        roles: &HashMap<RoleId, Role>,
        kinds: &HashMap<RoleId, LoopKind>,
        now_ms: i64,
    ) -> Result<Option<Baseline>, crate::RuntimeError> {
        let groups = borrow_groups(role, roles, kinds);
        if groups.is_empty() {
            return Ok(None);
        }
        let own = self.history(role, now_ms).await?;
        let mut tasks = (BaselineSource::Role, String::new(), own.tasks.clone());
        let mut turns = (BaselineSource::Role, String::new(), own.turns.clone());
        let mut tasks_ok = own.baseline.has_tasks();
        let mut turns_ok = own.baseline.has_turns() && own.baseline.ms_per_step.is_some();
        for group in groups {
            if tasks_ok && turns_ok {
                break;
            }
            let mut union_tasks = Vec::new();
            let mut union_turns = Vec::new();
            for r in &group.roles {
                let h = self.history(r, now_ms).await?;
                union_tasks.extend_from_slice(&h.tasks);
                union_turns.extend_from_slice(&h.turns);
            }
            let probe = Baseline::new(union_tasks.clone(), &union_turns);
            if !tasks_ok && probe.has_tasks() {
                tasks = (group.layer, group.label.clone(), union_tasks);
                tasks_ok = true;
            }
            if !turns_ok && probe.has_turns() && probe.ms_per_step.is_some() {
                turns = (group.layer, group.label.clone(), union_turns);
                turns_ok = true;
            }
        }
        if tasks.0 == BaselineSource::Role && turns.0 == BaselineSource::Role {
            return Ok(None);
        }
        Ok(Some(Baseline::borrowed(
            tasks.2, tasks.0, tasks.1, &turns.2, turns.0, turns.1,
        )))
    }
}

/// 一个岗位的历史样本和由它算的基线。借的时候要把几个岗位的样本并起来重算，所以样本也留着。
pub struct RoleHistory {
    pub tasks: Vec<TaskSample>,
    pub turns: Vec<TurnRecord>,
    pub baseline: Arc<Baseline>,
}

impl RoleHistory {
    pub fn new(tasks: Vec<TaskSample>, turns: Vec<TurnRecord>) -> Self {
        let baseline = Arc::new(Baseline::new(tasks.clone(), &turns));
        Self { tasks, turns, baseline }
    }
}

/// 岗位走哪种循环：内置循环，或某一种外部引擎（`codex`、`claude_code` 等）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LoopKind {
    Builtin,
    Engine(String),
}

/// 从员工表看每个岗位走哪种循环。没有员工的岗位看不出来，不在表里，也就不借给别人（F-25）。
pub fn role_kinds(agents: &[Agent]) -> HashMap<RoleId, LoopKind> {
    agents
        .iter()
        .map(|a| {
            let kind = a.engine_kind.clone().map_or(LoopKind::Builtin, LoopKind::Engine);
            (a.role.clone(), kind)
        })
        .collect()
}

/// 借历史的一层：哪些岗位（含本岗位）、依据里怎么说。
#[derive(Clone, Debug, PartialEq)]
pub struct BorrowGroup {
    pub layer: BaselineSource,
    pub roles: Vec<RoleId>,
    pub label: String,
}

/// 本岗位历史不够时依次试的几层（F-25，progress-design 第 7.2 节），从窄到宽：
/// 1. 同一种循环、同一个默认模型、自报计划开关一样的岗位（`same_model`）。外部引擎的岗位看不到引擎用的模型，跳过这一层；
/// 2. 同一种循环、自报计划开关一样的全部岗位（`same_kind`）。
///
/// 只借现在配置里有、而且有员工（看得出走哪种循环）的岗位；每一层都包括本岗位。和上一层是同一组岗位、
/// 或者只有本岗位自己的层跳过。
pub fn borrow_groups(
    role: &RoleId,
    roles: &HashMap<RoleId, Role>,
    kinds: &HashMap<RoleId, LoopKind>,
) -> Vec<BorrowGroup> {
    let (Some(me), Some(kind)) = (roles.get(role), kinds.get(role)) else {
        return Vec::new();
    };
    let mut same_kind: Vec<&Role> = roles
        .values()
        .filter(|r| kinds.get(&r.id) == Some(kind) && r.report_plan == me.report_plan)
        .collect();
    same_kind.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    let ids = |list: &[&Role]| -> Vec<RoleId> { list.iter().map(|r| r.id.clone()).collect() };
    let mut out: Vec<BorrowGroup> = Vec::new();
    if *kind == LoopKind::Builtin {
        let same_model: Vec<&Role> = same_kind
            .iter()
            .copied()
            .filter(|r| r.model.default == me.model.default)
            .collect();
        if same_model.len() > 1 {
            out.push(BorrowGroup {
                layer: BaselineSource::SameModel,
                roles: ids(&same_model),
                label: format!("同样用 {} 的岗位", me.model.default),
            });
        }
    }
    let wider = ids(&same_kind);
    if wider.len() > 1 && out.last().is_none_or(|g| g.roles != wider) {
        out.push(BorrowGroup {
            layer: BaselineSource::SameKind,
            roles: wider,
            label: match kind {
                LoopKind::Builtin => "所有内置循环岗位".to_string(),
                LoopKind::Engine(k) => format!("所有用 {k} 的岗位"),
            },
        });
    }
    out
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
