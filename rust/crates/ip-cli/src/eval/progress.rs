//! `ip eval` 的任务题（backlog F-24 ③）：把题目当成人派的任务交给员工，等任务结束；
//! 一边跑一边隔一会儿记一次主机的进度估计（`Runtime::progress`），结束后和实际对比，看估得准不准。
//! 员工发选择卡片时，过几秒按推荐项替人回答。
//!
//! 主机估的“预计做完”只算干活的时间，不算等人回答的时间（`docs/ip/progress-design.md`），
//! 所以对答案时“实际还要多久”“实际进度”都扣掉卡片在等人的那几段。

use std::time::{Duration, Instant};

use anyhow::Context;
use ip_core::{AgentId, ApprovalId, ApprovalSubject, Author, PlanStepStatus, TaskId, TaskStatus, ThreadId, now_ms};
use ip_models::Usage;
use ip_runtime::progress::{AttentionKind, MAX_FRACTION, ProgressBoard, ProgressPhase};
use ip_runtime::{NewTask, RuntimeEvent, TaskUpdate};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::MissedTickBehavior;

/// 多久记一次估计。
const SAMPLE_EVERY: Duration = Duration::from_millis(500);
/// 员工这一轮结束、没有卡片在等、任务也没关：再等这么久还是这样，就算员工忘了关任务，由评测替它设成 done。
const IDLE_GRACE: Duration = Duration::from_secs(5);
/// 在实际干活时间的几成处对答案。
pub const CHECKPOINTS: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 0.9];
/// App 重拉进度表的节奏（`apps/flutter/lib/src/app_state.dart`）：员工走一步、一轮开始或结束、任务或卡片变了以后，
/// 最后一次变化过 1 秒重拉。
const APP_DEBOUNCE_MS: i64 = 1_000;

/// 一次记下的估计。时刻都相对任务建好的时刻，毫秒。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sample {
    pub t: i64,
    pub phase: ProgressPhase,
    pub fraction: Option<f64>,
    pub eta: Option<i64>,
    pub eta_late: Option<i64>,
    pub steps_done: u32,
    /// 计划做完几步、一共几步；没有计划时为空。
    pub plan: Option<(u32, u32)>,
    /// 计划里还没做完、要人拍板的步骤数。
    pub plan_human: u32,
    /// 这时对“会不会问人”的预测。
    pub question: Option<QuestionGuess>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuestionGuess {
    /// `likely_question`（按历史）或 `planned_question`（计划里写了）。
    pub kind: AttentionKind,
    pub at: i64,
    pub late: Option<i64>,
    /// 按历史的可能性；计划里写了的记 1。
    pub likelihood: f64,
}

/// 一道任务题的全过程。
#[derive(Debug, Serialize, Deserialize)]
pub struct Trace {
    pub task_id: TaskId,
    /// 只用来攒历史，不算进准确度统计。
    pub warmup: bool,
    pub status: TaskStatus,
    /// 任务结束的时刻（相对建好）。员工自己设成 done 的取那一刻；评测替它关的取最后一轮结束的时刻。
    pub done: i64,
    pub closed_by_agent: bool,
    /// 员工发的卡片：发出、被回答的时刻。
    pub questions: Vec<(i64, i64)>,
    pub samples: Vec<Sample>,
}

impl Trace {
    /// `[from, to]` 里有多久卡片在等人。
    fn waiting(&self, from: i64, to: i64) -> i64 {
        self.questions
            .iter()
            .map(|&(asked, answered)| (answered.min(to) - asked.max(from)).max(0))
            .sum()
    }

    /// 到 `t` 为止干活的时间：经过的时间扣掉等人的时间。
    fn active(&self, t: i64) -> i64 {
        t - self.waiting(0, t)
    }

    /// 能拿来对答案：按时做完了，有记录。
    fn usable(&self) -> bool {
        !self.warmup && self.status == TaskStatus::Done && self.done > 0 && !self.samples.is_empty()
    }

    /// App 上在 `t` 时刻看到的这个任务的进度条，按 App 的刷新节奏和画法模拟：
    /// 进度表有变化（走了一步、状态或计划变了）后过 1 秒重拉，两次重拉之间在做的按预计做完的时刻往前推，
    /// 最多 95%（`apps/flutter/lib/src/progress.dart` 的 `fractionAt`）。还没拉到、或估不出时为空。
    fn shown(&self, t: i64) -> Option<f64> {
        let mut refreshes = Vec::new();
        let mut pending: Option<i64> = None;
        let mut prev: Option<&Sample> = None;
        for s in &self.samples {
            if let Some(r) = pending.filter(|r| *r <= s.t) {
                refreshes.push(r);
                pending = None;
            }
            let changed = prev.is_none_or(|p| p.steps_done != s.steps_done || p.phase != s.phase || p.plan != s.plan);
            if changed {
                // 1 秒内又有变化就往后推（App 每来一个事件重新计时）。
                pending = Some(s.t + APP_DEBOUNCE_MS);
            }
            prev = Some(s);
        }
        refreshes.extend(pending);
        let r = *refreshes.iter().rev().find(|r| **r <= t)?;
        let board = self.samples.iter().take_while(|s| s.t <= r).last()?;
        let f0 = board.fraction?;
        let eta = board
            .eta
            .filter(|_| board.phase == ProgressPhase::Working && f0 < MAX_FRACTION);
        let Some(eta) = eta else {
            return Some(f0);
        };
        let span = eta - board.t;
        if span <= 0 {
            return Some(f0.max(MAX_FRACTION));
        }
        let k = ((t - board.t) as f64 / span as f64).clamp(0.0, 1.0);
        Some((f0 + (1.0 - f0) * k).min(MAX_FRACTION))
    }
}

/// 跑完一道任务题的结果。
pub struct Driven {
    pub thread: ThreadId,
    pub cost: f64,
    pub usage: Usage,
    pub steps: u32,
    pub error: Option<String>,
    pub elapsed_ms: u64,
    pub trace: Trace,
}

/// 建一个人派给 `agent` 的任务，等它结束，一路记估计、替人回答卡片。
pub async fn drive(
    app: &ip_server::App,
    agent: &AgentId,
    title: &str,
    description: &str,
    answer_after: Duration,
    warmup: bool,
    timeout: Duration,
) -> anyhow::Result<Driven> {
    let runtime = app.runtime();
    let mut events = runtime.subscribe();
    let new = NewTask {
        title: title.to_owned(),
        description: description.to_owned(),
        role: None,
        assignee: Some(agent.clone()),
        thread_id: None,
        origin_thread_id: None,
        due_ms: None,
        needs_approval: false,
    };
    let task = ip_server::create_task(app, new, "eval".into())
        .await
        .map_err(anyhow::Error::msg)?;
    let thread = task.thread_id.clone().context("任务没有执行对话")?;
    let created = task.created_at_ms;
    let started = Instant::now();

    let mut tick = tokio::time::interval(SAMPLE_EVERY);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut trace = Trace {
        task_id: task.id.clone(),
        warmup,
        status: task.status,
        done: 0,
        closed_by_agent: false,
        questions: Vec::new(),
        samples: Vec::new(),
    };
    // 在等回答的卡片：id、到点回答的时刻、选哪项、在 `trace.questions` 里的序号。
    let mut cards: Vec<(ApprovalId, Instant, u32, usize)> = Vec::new();
    let (mut cost, mut steps, mut turns, mut error) = (0.0, 0, 0, None);
    let mut usage = Usage::default();
    let mut running = false;
    let mut last_end = created;
    let mut closed_at: Option<i64> = None;
    let mut idle_since: Option<Instant> = None;
    loop {
        if started.elapsed() >= timeout {
            error = Some(format!("{} 秒内没有结束", timeout.as_secs()));
            break;
        }
        tokio::select! {
            _ = tick.tick() => {
                if closed_at.is_none() {
                    let now = now_ms();
                    if let Some(s) = sample(&runtime.progress(now).await?, agent, &task.id, created) {
                        trace.samples.push(s);
                    }
                }
                let due: Vec<_> = cards.iter().filter(|c| c.1 <= Instant::now()).cloned().collect();
                for (id, _, choice, i) in due {
                    ip_server::resolve_approval(app, &id, choice, "eval".into(), None)
                        .await
                        .map_err(anyhow::Error::msg)?;
                    trace.questions[i].1 = now_ms() - created;
                    cards.retain(|c| c.0 != id);
                }
            }
            event = events.recv() => match event {
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => anyhow::bail!("运行时已关闭"),
                Ok(RuntimeEvent::TurnStarted { agent_id, thread_id }) if agent_id == *agent && thread_id == thread => {
                    running = true;
                }
                Ok(RuntimeEvent::TurnFinished { agent_id, thread_id, steps: s, usage: u, cost_usd, .. })
                    if agent_id == *agent && thread_id == thread =>
                {
                    running = false;
                    cost += cost_usd;
                    steps += s;
                    turns += 1;
                    usage.prompt_tokens += u.prompt_tokens;
                    usage.completion_tokens += u.completion_tokens;
                    usage.cached_tokens += u.cached_tokens;
                    usage.cache_write_tokens += u.cache_write_tokens;
                    last_end = now_ms();
                }
                Ok(RuntimeEvent::TurnFailed { agent_id, thread_id, error: e }) if agent_id == *agent && thread_id == thread => {
                    running = false;
                    turns += 1;
                    error = Some(e);
                    last_end = now_ms();
                }
                Ok(RuntimeEvent::TurnCancelled { agent_id, thread_id, .. }) if agent_id == *agent && thread_id == thread => {
                    running = false;
                    last_end = now_ms();
                }
                Ok(RuntimeEvent::TaskChanged { task: t }) if t.id == task.id => {
                    trace.status = t.status;
                    if t.status.is_closed() && closed_at.is_none() {
                        closed_at = Some(t.updated_at_ms - created);
                    }
                }
                Ok(RuntimeEvent::ApprovalChanged { approval }) if approval.is_pending() => {
                    if let ApprovalSubject::AgentQuestion { agent_id, thread_id } = &approval.subject
                        && agent_id == agent
                        && *thread_id == thread
                        && !cards.iter().any(|c| c.0 == approval.id)
                    {
                        trace.questions.push((approval.created_at_ms - created, i64::MAX));
                        cards.push((
                            approval.id.clone(),
                            Instant::now() + answer_after,
                            approval.recommended.unwrap_or(0),
                            trace.questions.len() - 1,
                        ));
                    }
                }
                Ok(_) => {}
            },
        }
        // 员工关了任务、这一轮也跑完了：结束。
        if closed_at.is_some() && !running {
            break;
        }
        // 这一轮跑完、没有卡片在等、任务没关：等一会儿，还是这样就结束（失败的、受阻的就停在那里）。
        if !running && cards.is_empty() && turns > 0 {
            let since = *idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= IDLE_GRACE {
                break;
            }
        } else {
            idle_since = None;
        }
    }
    let elapsed_ms = started.elapsed().as_millis() as u64;
    match closed_at {
        Some(done) => {
            trace.done = done;
            trace.closed_by_agent = true;
        }
        None => {
            trace.done = last_end - created;
            // 员工做完了却忘了关：替它设成 done，好让后面的题有历史可用；受阻、失败的不动。
            if error.is_none() && matches!(trace.status, TaskStatus::Open | TaskStatus::InProgress) {
                let update = TaskUpdate {
                    status: Some(TaskStatus::Done),
                    result: Some("评测替员工关的".into()),
                    ..TaskUpdate::default()
                };
                let t = runtime.update_task(&task.id, update, &Author::human("eval")).await?;
                trace.status = t.status;
            }
        }
    }
    // 没回答的卡片不算“等人”到无限远。
    for q in &mut trace.questions {
        q.1 = q.1.min(trace.done.max(q.0));
    }
    Ok(Driven {
        thread,
        cost,
        usage,
        steps,
        error,
        elapsed_ms,
        trace,
    })
}

/// 从一张进度表里取出这个任务的估计。
fn sample(board: &ProgressBoard, agent: &AgentId, task: &TaskId, created: i64) -> Option<Sample> {
    let me = board.agents.iter().find(|a| &a.agent_id == agent)?;
    let e = me.tasks.iter().find(|e| e.task_id.as_ref() == Some(task))?;
    let question = board
        .attention
        .iter()
        .find(|p| {
            p.task_id.as_ref() == Some(task)
                && matches!(p.kind, AttentionKind::LikelyQuestion | AttentionKind::PlannedQuestion)
        })
        .map(|p| QuestionGuess {
            kind: p.kind,
            at: p.at_ms - created,
            late: p.late_ms.map(|l| l - created),
            likelihood: p.likelihood.unwrap_or(1.0),
        });
    let plan = e.plan.as_ref().map(|steps| {
        let done = steps.iter().filter(|s| s.status == PlanStepStatus::Completed).count();
        (done as u32, steps.len() as u32)
    });
    let plan_human = e.plan.as_ref().map_or(0, |steps| {
        steps
            .iter()
            .filter(|s| s.needs_human && s.status != PlanStepStatus::Completed)
            .count() as u32
    });
    Some(Sample {
        t: board.now_ms - created,
        phase: e.phase,
        fraction: e.fraction,
        eta: e.eta_ms.map(|x| x - created),
        eta_late: e.eta_late_ms.map(|x| x - created),
        steps_done: e.steps_done,
        plan,
        plan_human,
        question: question.filter(|_| matches!(e.phase, ProgressPhase::Working | ProgressPhase::Queued)),
    })
}

// ---------------------------------------------------------------------------
// 对答案

/// 在实际干活时间的某一成处，各任务的估计和实际差多少。
#[derive(Debug, Default, Serialize)]
pub struct Checkpoint {
    /// 走到实际干活时间的几成。
    pub at: f64,
    /// 拿来对答案的任务数。
    pub tasks: usize,
    /// 这时有进度比例、有预计时刻、有最晚时刻、按计划估的任务数。
    pub with_fraction: usize,
    pub with_eta: usize,
    pub with_late: usize,
    pub by_plan: usize,
    /// 进度条减实际进度（按干活时间），平均绝对误差和平均偏差，百分点。正的是进度条走快了。
    pub fraction_mae: Option<f64>,
    pub fraction_bias: Option<f64>,
    /// 同样的比较，换成 App 上看到的进度条（主机给的比例在两次重拉之间按预计时刻往前推，见 `Trace::shown`）。
    pub with_shown: usize,
    pub shown_mae: Option<f64>,
    pub shown_bias: Option<f64>,
    /// 估的剩余时间减实际剩余时间（秒）：绝对误差的中位数、带正负的中位数。正的是估晚了（说得比实际慢）。
    pub eta_abs_p50_s: Option<f64>,
    pub eta_err_p50_s: Option<f64>,
    /// 估的剩余时间 ÷ 实际剩余时间的中位数；1 最好。
    pub remaining_ratio_p50: Option<f64>,
    /// 实际做完没晚于“最晚时刻”的比例（有最晚时刻的任务里），设计目标约 80%。
    pub late_coverage: Option<f64>,
}

/// 会不会问人：主机预测的和员工实际问没问。
#[derive(Debug, Default, Serialize)]
pub struct QuestionStats {
    pub tasks: usize,
    /// 实际发了卡片的任务数。
    pub asked: usize,
    /// 问之前（没问的：整个任务里）主机说过会问的任务里，问了的、没问的；问了但没说过的。
    pub predicted_asked: usize,
    pub predicted_not_asked: usize,
    pub missed: usize,
    /// 其中计划里标了要人拍板的：问了的、没问的；问了但计划没标的（有计划的任务里）。
    pub plan_flagged_asked: usize,
    pub plan_flagged_not_asked: usize,
    pub plan_missed: usize,
    /// 第一次有估计时说的可能性（没说记 0）的 Brier 分数，越小越好；全猜 0.5 是 0.25。
    pub brier_first: Option<f64>,
    /// 问了、问之前也预测了的：最后一次预测的时刻减实际问的时刻（秒），绝对误差中位数。
    pub at_abs_p50_s: Option<f64>,
}

#[derive(Debug, Default, Serialize)]
pub struct Accuracy {
    pub checkpoints: Vec<Checkpoint>,
    pub questions: QuestionStats,
}

/// 把各题的过程合起来对答案。只算非热身、员工做完（done）的任务。
pub fn accuracy<'a>(traces: impl IntoIterator<Item = &'a Trace>) -> Accuracy {
    let traces: Vec<&Trace> = traces.into_iter().filter(|t| t.usable()).collect();
    let checkpoints = CHECKPOINTS.iter().map(|&at| checkpoint(&traces, at)).collect();
    Accuracy {
        checkpoints,
        questions: questions(&traces),
    }
}

/// 走到干活时间 `at` 成时、最后一次在时间轴上（在做或排队）的记录。
fn at_checkpoint(trace: &Trace, at: f64) -> Option<&Sample> {
    let target = at * trace.active(trace.done) as f64;
    trace
        .samples
        .iter()
        .filter(|s| matches!(s.phase, ProgressPhase::Working | ProgressPhase::Queued))
        .take_while(|s| trace.active(s.t) as f64 <= target)
        .last()
}

fn checkpoint(traces: &[&Trace], at: f64) -> Checkpoint {
    let mut c = Checkpoint {
        at,
        tasks: traces.len(),
        ..Checkpoint::default()
    };
    let (mut fraction_err, mut shown_err) = (Vec::new(), Vec::new());
    let (mut eta_err, mut ratios, mut covered) = (Vec::new(), Vec::new(), Vec::new());
    for trace in traces {
        let Some(s) = at_checkpoint(trace, at) else {
            continue;
        };
        let total = trace.active(trace.done).max(1) as f64;
        let actual_left = (trace.active(trace.done) - trace.active(s.t)) as f64;
        if s.plan.is_some() {
            c.by_plan += 1;
        }
        let actual = trace.active(s.t) as f64 / total;
        if let Some(f) = s.fraction {
            c.with_fraction += 1;
            fraction_err.push(f - actual);
        }
        if let Some(f) = trace.shown(s.t) {
            c.with_shown += 1;
            shown_err.push(f - actual);
        }
        if let Some(eta) = s.eta {
            c.with_eta += 1;
            let left = (eta - s.t) as f64;
            eta_err.push((left - actual_left) / 1000.0);
            if actual_left > 0.0 {
                ratios.push(left / actual_left);
            }
        }
        if let Some(late) = s.eta_late {
            c.with_late += 1;
            covered.push(late - s.t >= actual_left as i64);
        }
    }
    (c.fraction_mae, c.fraction_bias) = mae_bias(&fraction_err);
    (c.shown_mae, c.shown_bias) = mae_bias(&shown_err);
    c.eta_abs_p50_s = median(eta_err.iter().map(|e| e.abs()).collect()).map(round1);
    c.eta_err_p50_s = median(eta_err).map(round1);
    c.remaining_ratio_p50 = median(ratios).map(|r| (r * 100.0).round() / 100.0);
    if !covered.is_empty() {
        c.late_coverage = Some(round2(
            covered.iter().filter(|x| **x).count() as f64 / covered.len() as f64,
        ));
    }
    c
}

fn questions(traces: &[&Trace]) -> QuestionStats {
    let mut q = QuestionStats {
        tasks: traces.len(),
        ..QuestionStats::default()
    };
    let (mut brier, mut at_err) = (Vec::new(), Vec::new());
    for trace in traces {
        let first_ask = trace.questions.first().map(|&(asked, _)| asked);
        let asked = first_ask.is_some();
        let before: Vec<&Sample> = trace
            .samples
            .iter()
            .filter(|s| first_ask.is_none_or(|a| s.t < a))
            .collect();
        let predicted = before.iter().any(|s| s.question.is_some());
        let had_plan = trace.samples.iter().any(|s| s.plan.is_some());
        let flagged = before.iter().any(|s| s.plan_human > 0);
        if asked {
            q.asked += 1;
        }
        match (predicted, asked) {
            (true, true) => q.predicted_asked += 1,
            (true, false) => q.predicted_not_asked += 1,
            (false, true) => q.missed += 1,
            (false, false) => {}
        }
        if had_plan {
            match (flagged, asked) {
                (true, true) => q.plan_flagged_asked += 1,
                (true, false) => q.plan_flagged_not_asked += 1,
                (false, true) => q.plan_missed += 1,
                (false, false) => {}
            }
        }
        if let Some(first) = trace.samples.first() {
            let p = first.question.as_ref().map_or(0.0, |g| g.likelihood);
            let y = if asked { 1.0 } else { 0.0 };
            brier.push((p - y) * (p - y));
        }
        if let (Some(a), Some(guess)) = (first_ask, before.iter().rev().find_map(|s| s.question.as_ref())) {
            at_err.push((guess.at - a).abs() as f64 / 1000.0);
        }
    }
    if !brier.is_empty() {
        q.brier_first = Some(round2(brier.iter().sum::<f64>() / brier.len() as f64));
    }
    q.at_abs_p50_s = median(at_err).map(round1);
    q
}

/// 平均绝对误差和平均偏差，换算成百分点；没有样本时为空。
fn mae_bias(errors: &[f64]) -> (Option<f64>, Option<f64>) {
    if errors.is_empty() {
        return (None, None);
    }
    let n = errors.len() as f64;
    (
        Some(round1(errors.iter().map(|e| e.abs()).sum::<f64>() / n * 100.0)),
        Some(round1(errors.iter().sum::<f64>() / n * 100.0)),
    )
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    Some(if v.len().is_multiple_of(2) {
        (v[mid - 1] + v[mid]) / 2.0
    } else {
        v[mid]
    })
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// 一题跑完后的一行：问没问人，一半时估的和实际。
pub fn print_trace(trace: &Trace) {
    let active = trace.active(trace.done);
    let mut line = format!(
        "  进度：记了 {} 次估计；干活 {:.1} 秒{}",
        trace.samples.len(),
        active as f64 / 1000.0,
        if trace.questions.is_empty() {
            String::new()
        } else {
            format!("，问了人 {} 次", trace.questions.len())
        }
    );
    if !trace.closed_by_agent {
        line.push_str("，员工没关任务");
    }
    if let Some(s) = at_checkpoint(trace, 0.5) {
        let left = (active - trace.active(s.t)) as f64 / 1000.0;
        line.push_str(&format!(
            "；一半时：进度条 {}，估还要 {}（实际 {left:.1} 秒）",
            s.fraction.map_or("—".into(), |f| format!("{:.0}%", f * 100.0)),
            s.eta
                .map_or("—".into(), |e| format!("{:.1} 秒", (e - s.t) as f64 / 1000.0)),
        ));
    }
    println!("{line}");
}

/// 汇总表。
pub fn print_accuracy(acc: &Accuracy) {
    let opt = |v: Option<f64>, unit: &str| v.map_or("—".to_string(), |x| format!("{x}{unit}"));
    println!("\n进度估计准不准（{} 个任务，不含热身）：", acc.questions.tasks);
    println!(
        "  走到  有进度/有时间/有最晚  按计划  进度误差(偏差)  App 上看到的(偏差)  剩余时间误差中位数(偏差)  估÷实  兜住"
    );
    for c in &acc.checkpoints {
        println!(
            "  {:>3.0}%  {}/{}/{}  {}  {}({})  {}({})  {}({})  {}  {}",
            c.at * 100.0,
            c.with_fraction,
            c.with_eta,
            c.with_late,
            c.by_plan,
            opt(c.fraction_mae, "pt"),
            opt(c.fraction_bias, "pt"),
            opt(c.shown_mae, "pt"),
            opt(c.shown_bias, "pt"),
            opt(c.eta_abs_p50_s, "s"),
            opt(c.eta_err_p50_s, "s"),
            opt(c.remaining_ratio_p50, ""),
            c.late_coverage.map_or("—".into(), |x| format!("{:.0}%", x * 100.0)),
        );
    }
    let q = &acc.questions;
    println!(
        "  问人：{} 个任务问了；预测过且问了 {}，预测过没问 {}，没预测却问了 {}；计划标了且问了 {}，标了没问 {}，没标却问了 {}；开头预测的 Brier {}；时刻误差中位数 {}",
        q.asked,
        q.predicted_asked,
        q.predicted_not_asked,
        q.missed,
        q.plan_flagged_asked,
        q.plan_flagged_not_asked,
        q.plan_missed,
        opt(q.brier_first, ""),
        opt(q.at_abs_p50_s, "s"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: i64, fraction: f64, eta: i64, late: Option<i64>) -> Sample {
        Sample {
            t,
            phase: ProgressPhase::Working,
            fraction: Some(fraction),
            eta: Some(eta),
            eta_late: late,
            steps_done: 0,
            plan: None,
            plan_human: 0,
            question: None,
        }
    }

    fn trace(done: i64, questions: Vec<(i64, i64)>, samples: Vec<Sample>) -> Trace {
        Trace {
            task_id: TaskId::from("t"),
            warmup: false,
            status: TaskStatus::Done,
            done,
            closed_by_agent: true,
            questions,
            samples,
        }
    }

    /// 等人的时间不算干活：10 秒的任务里卡片等了 4 秒，干活 6 秒。
    #[test]
    fn waiting_for_a_human_is_not_work() {
        let t = trace(10_000, vec![(2_000, 6_000)], vec![]);
        assert_eq!(t.active(10_000), 6_000);
        assert_eq!(t.active(4_000), 2_000);
        assert_eq!(t.active(7_000), 3_000);
        assert_eq!(t.waiting(5_000, 10_000), 1_000);
    }

    /// 一半时估的剩余时间和实际一样、进度也对：误差都是 0，最晚时刻兜住了。
    #[test]
    fn exact_estimates_score_zero() {
        let t = trace(
            10_000,
            vec![],
            vec![s(1_000, 0.1, 10_000, Some(12_000)), s(5_000, 0.5, 10_000, Some(11_000))],
        );
        let acc = accuracy([&t]);
        let half = acc.checkpoints.iter().find(|c| c.at == 0.5).unwrap();
        assert_eq!(half.with_eta, 1);
        assert_eq!(half.fraction_mae, Some(0.0));
        assert_eq!(half.eta_err_p50_s, Some(0.0));
        assert_eq!(half.remaining_ratio_p50, Some(1.0));
        assert_eq!(half.late_coverage, Some(1.0));
        // 走到一成时只有第一条记录。
        let first = &acc.checkpoints[0];
        assert_eq!(first.fraction_mae, Some(0.0));
    }

    /// 估晚了是正的，最晚时刻早于实际的不算兜住；热身题不算。
    #[test]
    fn late_estimates_are_positive_and_warmups_are_skipped() {
        let t = trace(10_000, vec![], vec![s(5_000, 0.3, 13_000, Some(9_000))]);
        let mut warm = trace(10_000, vec![], vec![s(5_000, 0.9, 6_000, None)]);
        warm.warmup = true;
        let acc = accuracy([&t, &warm]);
        let half = acc.checkpoints.iter().find(|c| c.at == 0.5).unwrap();
        assert_eq!(half.tasks, 1);
        assert_eq!(half.eta_err_p50_s, Some(3.0));
        assert_eq!(half.fraction_bias, Some(-20.0));
        assert_eq!(half.remaining_ratio_p50, Some(1.6));
        assert_eq!(half.late_coverage, Some(0.0));
    }

    /// App 上看到的进度条：变化后 1 秒才拉到，之后按预计时刻往前推，最多 95%。
    #[test]
    fn shown_bar_follows_the_app() {
        let t = trace(
            10_000,
            vec![],
            vec![
                s(0, 0.2, 4_000, None),
                s(500, 0.2, 4_000, None),
                s(1_000, 0.2, 4_000, None),
            ],
        );
        // 第一条记录在 0 毫秒，1 秒后才拉到。
        assert_eq!(t.shown(500), None);
        // 拉到的是 1 秒时的表：0.2 往 4 秒时的 100% 推，到 2 秒推了 (2 - 1) / (4 - 1)。
        let f = t.shown(2_000).unwrap();
        assert!((f - (0.2 + 0.8 / 3.0)).abs() < 1e-9, "{f}");
        // 过了预计时刻停在 95%。
        assert_eq!(t.shown(9_000), Some(MAX_FRACTION));
    }

    /// 问人的预测：问之前说过会问、也问了；计划标了没问；开头的可能性算 Brier。
    #[test]
    fn question_predictions_are_scored() {
        let mut a = s(1_000, 0.1, 9_000, None);
        a.question = Some(QuestionGuess {
            kind: AttentionKind::LikelyQuestion,
            at: 3_000,
            late: None,
            likelihood: 0.6,
        });
        let asked = trace(10_000, vec![(4_000, 5_000)], vec![a]);
        let mut b = s(1_000, 0.1, 9_000, None);
        b.plan = Some((0, 3));
        b.plan_human = 1;
        b.question = Some(QuestionGuess {
            kind: AttentionKind::PlannedQuestion,
            at: 5_000,
            late: None,
            likelihood: 1.0,
        });
        let not_asked = trace(10_000, vec![], vec![b]);
        let q = accuracy([&asked, &not_asked]).questions;
        assert_eq!(
            (q.asked, q.predicted_asked, q.predicted_not_asked, q.missed),
            (1, 1, 1, 0)
        );
        assert_eq!(
            (q.plan_flagged_asked, q.plan_flagged_not_asked, q.plan_missed),
            (0, 1, 0)
        );
        // (0.6 - 1)² = 0.16，(1 - 0)² = 1，平均 0.58。
        assert_eq!(q.brier_first, Some(0.58));
        assert_eq!(q.at_abs_p50_s, Some(1.0));
    }
}
