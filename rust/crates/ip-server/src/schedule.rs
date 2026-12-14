//! 定时任务：`ip.yaml` 的 `schedules`，到点按 cron 表达式给岗位或员工发一条消息；
//! 不写 `to` 时按路由规则分派，和人在控制台里选“自动分派”一样。
//!
//! 每次运行开一段新对话，消息署名“定时任务·<id>”。服务停机期间错过的时刻不补跑；
//! 最近 [`KEEP_RUNS`] 次运行的时间和结果存在 `settings` 表的 `schedule.runs.<id>` 里（新的在前；
//! 旧版本只存了上次一条，在 `schedule.last.<id>`，读不到新的时读它），控制台任务页能看到。
//!
//! 一次运行花了多久（D-48）不另记：按这段对话里记下的轮次（`turns` 表）算，从触发到最后一轮做完；
//! 对话还有轮次在跑或排队时算“运行中”。员工后来又被叫回这段对话（比如委派的任务回报了），时长跟着变长。
//!
//! 员工这一轮失败（比如模型端点过载）时自动重试，默认 3 次，间隔 1、2、4 分钟；重试期间不通知人，
//! 都失败了才发一条“要人处理”的通知，并把这次运行记成失败。只对写了 `to` 的定时任务生效（按路由分派的
//! 事先不知道交给谁）。维护者 2026-12-02 定。
//!
//! 控制台和 App 能在线新建、改、停用、删除定时任务（`docs/ip/m2-spec.md` D-46），改动和在线改组织一样
//! 存在数据库里叠在 ip.yaml 上（`org_admin.rs`）；改完整张表替换，调度循环马上按新表重算下次运行时间。

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use ip_core::{AgentId, Author, OrgSpec, ThreadId, now_ms};
use ip_router::Target;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::App;
use crate::protocol::SendResult;

/// 一条定时任务的配置。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ScheduleSpec {
    pub id: String,
    #[serde(default)]
    pub description: String,
    /// 五段 cron：分 时 日 月 周（0 和 7 都是周日）。每段可写 `*`、`a`、`a-b`、逗号列表，
    /// 后面可加 `/n` 表示步长（如每 15 分钟：分钟段写星号加 `/15`）。
    pub cron: String,
    /// 按哪个时区解读 cron，写成相对 UTC 的偏移，如 `+08:00`。默认 `+00:00`。
    #[serde(default = "utc")]
    pub utc_offset: String,
    /// 发给哪个岗位（可指定员工、可要求升级模型）；省略时按路由规则分派。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to: Option<Target>,
    /// 到点发出的消息。
    pub text: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// 员工这一轮失败时最多重试几次（间隔 1、2、4… 分钟），都失败才通知人。默认 3，写 0 不重试。
    /// 只对写了 `to` 的生效。等于默认值时协议里不带。
    #[serde(default = "default_retries", skip_serializing_if = "is_default_retries")]
    #[ts(as = "Option<u32>", optional)]
    pub retries: u32,
}

/// 默认重试几次（维护者 2026-12-02 定：重试三次，还失败就通知）。
pub const DEFAULT_RETRIES: u32 = 3;
/// 重试最多几次，免得写错成很大的数一直重试。
const MAX_RETRIES: u32 = 10;
/// 第一次重试前等多久，之后每次翻倍。
const RETRY_BASE: Duration = Duration::from_secs(60);

fn default_retries() -> u32 {
    DEFAULT_RETRIES
}

fn is_default_retries(value: &u32) -> bool {
    *value == DEFAULT_RETRIES
}

fn utc() -> String {
    "+00:00".into()
}

fn yes() -> bool {
    true
}

/// 上次运行的情况。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LastRun {
    #[ts(type = "number")]
    pub at_ms: i64,
    pub ok: bool,
    /// 成功时是新对话的 id，失败时是原因。
    pub detail: String,
    /// 成功时是新对话。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub thread_id: Option<ThreadId>,
    /// 这次运行花了多久（D-48）：从触发到对话里最后一轮做完。失败的、还在跑的、还没跑过一轮的为空。
    /// 每次查询时按轮次记录现算，不存。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub duration_ms: Option<i64>,
    /// 对话里还有轮次在跑或排队（D-48）。不是时协议里不带。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub running: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// 每条定时任务留几次运行记录。
pub const KEEP_RUNS: usize = 20;

/// 控制台看到的一条定时任务。
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct ScheduleView {
    pub spec: ScheduleSpec,
    /// 下次运行的时间；停用或 cron 永远不会命中时为空。
    #[ts(type = "number | null")]
    pub next_run_ms: Option<i64>,
    pub last_run: Option<LastRun>,
    /// 最近做完的几次运行用时的中位数（D-48），按 [`KEEP_RUNS`] 次记录里成功、已经做完的算；一次都没有时不带。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub avg_duration_ms: Option<i64>,
    /// 今天（按这条定时任务的 `utc_offset`）的运行，新的在前（D-48）；今天还没跑过时不带。
    /// 新字段都可以不带，旧主机回的表 App 照样能解析。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<LastRun>>", optional)]
    pub today_runs: Vec<LastRun>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ScheduleError {
    #[error("定时任务 id `{0}` 只能包含字母、数字、`-` 和 `_`")]
    BadId(String),
    #[error("定时任务 id `{0}` 重复")]
    Duplicate(String),
    #[error("定时任务 `{0}` 的 cron 有误：{1}")]
    Cron(String, String),
    #[error("定时任务 `{0}` 的 utc_offset `{1}` 应写成 +08:00 这样的格式")]
    Offset(String, String),
    #[error("定时任务 `{0}` 的消息不能为空")]
    EmptyText(String),
    #[error("定时任务 `{0}` 发给的岗位 `{1}` 不存在")]
    UnknownRole(String, String),
    #[error("定时任务 `{0}` 指定的员工 `{1}` 不在岗位 `{2}` 里")]
    UnknownAgent(String, String, String),
    #[error("定时任务 `{0}` 的 retries 是 {1}，最多 10")]
    Retries(String, u32),
}

/// 编译好的定时任务表，挂在 [`App`] 上。
#[derive(Default)]
pub struct Schedules {
    items: Vec<(ScheduleSpec, Cron, i64)>,
    /// 每条定时任务最近的运行，新的在前。
    runs: Mutex<HashMap<String, VecDeque<LastRun>>>,
}

impl Schedules {
    /// 校验配置。`agents` 是 (员工 id, 岗位 id)。
    pub fn new(specs: Vec<ScheduleSpec>, org: &OrgSpec, agents: &[(String, String)]) -> Result<Self, ScheduleError> {
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for spec in specs {
            let id = spec.id.clone();
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Err(ScheduleError::BadId(id));
            }
            if !seen.insert(id.clone()) {
                return Err(ScheduleError::Duplicate(id));
            }
            let cron = Cron::parse(&spec.cron).map_err(|e| ScheduleError::Cron(id.clone(), e))?;
            let offset = parse_offset(&spec.utc_offset)
                .ok_or_else(|| ScheduleError::Offset(id.clone(), spec.utc_offset.clone()))?;
            if spec.text.trim().is_empty() {
                return Err(ScheduleError::EmptyText(id));
            }
            if spec.retries > MAX_RETRIES {
                return Err(ScheduleError::Retries(id, spec.retries));
            }
            if let Some(to) = &spec.to {
                if org.role(&to.role).is_none() {
                    return Err(ScheduleError::UnknownRole(id, to.role.to_string()));
                }
                if let Some(agent) = &to.agent
                    && !agents.iter().any(|(a, r)| a == agent.as_str() && r == to.role.as_str())
                {
                    return Err(ScheduleError::UnknownAgent(id, agent.to_string(), to.role.to_string()));
                }
            }
            items.push((spec, cron, offset));
        }
        Ok(Self {
            items,
            runs: Mutex::default(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn get(&self, id: &str) -> Option<&ScheduleSpec> {
        self.items.iter().map(|(s, ..)| s).find(|s| s.id == id)
    }

    fn runs(&self) -> std::sync::MutexGuard<'_, HashMap<String, VecDeque<LastRun>>> {
        self.runs.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 换表时带上旧表里还在的定时任务的运行记录。
    pub(crate) fn carry_last_from(&self, old: &Schedules) {
        let old = old.runs();
        let mut runs = self.runs();
        for (spec, ..) in &self.items {
            if let Some(list) = old.get(&spec.id) {
                runs.entry(spec.id.clone()).or_insert_with(|| list.clone());
            }
        }
    }

    /// 记下一次运行，返回要存的整份记录。
    fn record(&self, id: &str, run: LastRun) -> VecDeque<LastRun> {
        let mut runs = self.runs();
        let list = runs.entry(id.to_string()).or_default();
        list.push_front(run);
        list.truncate(KEEP_RUNS);
        list.clone()
    }

    /// 把开了 `thread` 的那次运行改记成失败（重试也没救回来），返回要存的整份记录；找不到时不改。
    fn mark_failed(&self, id: &str, thread: &ThreadId, detail: String) -> Option<VecDeque<LastRun>> {
        let mut runs = self.runs();
        let list = runs.get_mut(id)?;
        let run = list.iter_mut().find(|r| r.thread_id.as_ref() == Some(thread))?;
        run.ok = false;
        run.detail = detail;
        Some(list.clone())
    }

    /// 定时任务开的对话 → 定时任务 id。
    pub(crate) fn threads(&self) -> HashMap<ThreadId, String> {
        self.runs()
            .iter()
            .flat_map(|(id, list)| {
                list.iter()
                    .filter_map(|r| r.thread_id.clone())
                    .map(move |t| (t, id.clone()))
            })
            .collect()
    }

    /// 每条定时任务 `after_ms` 之后的下次运行时间。
    fn plan(&self, after_ms: i64) -> Vec<(String, Option<i64>)> {
        (0..self.items.len())
            .map(|i| (self.items[i].0.id.clone(), self.next(i, after_ms)))
            .collect()
    }

    fn next_for(&self, id: &str, after_ms: i64) -> Option<i64> {
        let i = self.items.iter().position(|(s, ..)| s.id == id)?;
        self.next(i, after_ms)
    }

    /// `after_ms` 之后（不含）第一次运行的时间。
    fn next(&self, i: usize, after_ms: i64) -> Option<i64> {
        let (spec, cron, offset) = &self.items[i];
        if !spec.enabled {
            return None;
        }
        cron.next_after(after_ms, *offset)
    }

    /// 不带用时的表（不查轮次）。
    pub fn views(&self) -> Vec<ScheduleView> {
        self.views_with(now_ms(), &HashMap::new(), &std::collections::HashSet::new())
    }

    /// `finished` 是对话最后一轮做完的时刻，`busy` 是还有轮次在跑或排队的对话。
    fn views_with(
        &self,
        now: i64,
        finished: &HashMap<ThreadId, i64>,
        busy: &std::collections::HashSet<ThreadId>,
    ) -> Vec<ScheduleView> {
        let runs = self.runs();
        self.items
            .iter()
            .enumerate()
            .map(|(i, (spec, _, offset))| {
                let list: Vec<LastRun> = runs
                    .get(&spec.id)
                    .map(|l| l.iter().map(|r| with_duration(r.clone(), finished, busy)).collect())
                    .unwrap_or_default();
                let mut done: Vec<i64> = list.iter().filter_map(|r| r.duration_ms).collect();
                let day_start = day_start(now, *offset);
                ScheduleView {
                    spec: spec.clone(),
                    next_run_ms: self.next(i, now),
                    last_run: list.first().cloned(),
                    avg_duration_ms: median(&mut done),
                    today_runs: list.iter().filter(|r| r.at_ms >= day_start).cloned().collect(),
                }
            })
            .collect()
    }
}

/// 按轮次记录填上一次运行的用时和是否还在跑。
fn with_duration(
    mut run: LastRun,
    finished: &HashMap<ThreadId, i64>,
    busy: &std::collections::HashSet<ThreadId>,
) -> LastRun {
    let Some(thread) = run.thread_id.as_ref().filter(|_| run.ok) else {
        return run;
    };
    if busy.contains(thread) {
        run.running = true;
        run.duration_ms = None;
    } else if let Some(end) = finished.get(thread) {
        run.duration_ms = Some((end - run.at_ms).max(0));
    }
    run
}

/// `offset_min` 时区里 `now` 所在那天的零点（毫秒）。
fn day_start(now: i64, offset_min: i64) -> i64 {
    let local_min = now.div_euclid(60_000) + offset_min;
    (local_min.div_euclid(1440) * 1440 - offset_min) * 60_000
}

/// 中位数（偶数个取中间两个的平均）；空时为空。
fn median(values: &mut [i64]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let n = values.len();
    Some(if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2
    })
}

/// 控制台和 App 看到的定时任务表，带每次运行的用时（D-48）。
pub async fn views(app: &App) -> Result<Vec<ScheduleView>, String> {
    let table = app.schedules();
    let threads: Vec<ThreadId> = table.threads().into_keys().collect();
    let finished: HashMap<ThreadId, i64> = if threads.is_empty() {
        HashMap::new()
    } else {
        app.runtime
            .store()
            .turn_totals(&threads)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|(_, t)| t.turns > 0)
            .map(|(th, t)| (th, t.last_finished_ms))
            .collect()
    };
    let live = app.runtime.live_snapshot();
    let busy: std::collections::HashSet<ThreadId> = live
        .running
        .into_values()
        .map(|r| r.thread_id)
        .chain(live.queued.into_values().flatten())
        .collect();
    Ok(table.views_with(now_ms(), &finished, &busy))
}

/// 在进度表上标出哪些是定时任务开的对话（D-48）。
pub(crate) fn tag_progress(app: &App, board: &mut ip_runtime::progress::ProgressBoard) {
    let threads = app.schedules().threads();
    if threads.is_empty() {
        return;
    }
    for agent in &mut board.agents {
        for e in agent.headline.iter_mut().chain(agent.tasks.iter_mut()) {
            e.schedule_id = threads.get(&e.thread_id).cloned();
        }
    }
}

impl Schedules {}

fn last_key(id: &str) -> String {
    format!("schedule.last.{id}")
}

fn runs_key(id: &str) -> String {
    format!("schedule.runs.{id}")
}

/// 读回运行记录（服务重启后控制台仍能看到）。
pub(crate) async fn load_last(app: &App) {
    let schedules = app.schedules();
    let store = app.runtime.store();
    for (spec, ..) in &schedules.items {
        let list = match store.setting(&runs_key(&spec.id)).await {
            Ok(Some(v)) => serde_json::from_value::<VecDeque<LastRun>>(v).ok(),
            _ => None,
        };
        let list = match list {
            Some(list) => list,
            // 旧版本只存了上次一条。
            None => match store.setting(&last_key(&spec.id)).await {
                Ok(Some(v)) => serde_json::from_value::<LastRun>(v).ok().into_iter().collect(),
                _ => continue,
            },
        };
        schedules.runs().insert(spec.id.clone(), list);
    }
}

/// 立即运行一次（到点运行和控制台“立即运行”都走这里），记下结果。
pub async fn run(app: &App, id: &str) -> Result<SendResult, String> {
    let spec = app
        .schedules()
        .get(id)
        .cloned()
        .ok_or_else(|| format!("没有定时任务 {id}"))?;
    // 先订阅事件、先让通知安静下来，再发消息：员工可能马上就开始、马上就失败。
    let thread = ThreadId::new();
    let retry = (spec.to.is_some() && spec.retries > 0).then(|| {
        app.notifier.quiet(&thread);
        app.runtime.subscribe()
    });
    let result = send(app, &spec, thread.clone()).await;
    match (&result, retry) {
        (
            Ok(SendResult {
                agent_id: Some(agent), ..
            }),
            Some(events),
        ) => {
            let escalate = spec.to.as_ref().is_some_and(|t| t.escalate);
            tokio::spawn(watch_retries(
                app.clone(),
                spec.id.clone(),
                agent.clone(),
                thread,
                spec.retries,
                escalate,
                RETRY_BASE,
                events,
            ));
        }
        (_, Some(_)) => app.notifier.unquiet(&thread),
        _ => {}
    }
    let run = LastRun {
        at_ms: now_ms(),
        ok: result.is_ok(),
        detail: match &result {
            Ok(r) => match &r.agent_id {
                Some(a) => format!("已交给 {a}"),
                None => "路由拿不准，已发审批卡片".into(),
            },
            Err(e) => e.clone(),
        },
        thread_id: result.as_ref().ok().map(|r| r.message.thread_id.clone()),
        duration_ms: None,
        running: false,
    };
    match &result {
        Ok(_) => tracing::info!(schedule = id, detail = %run.detail, "定时任务已运行"),
        Err(e) => tracing::warn!(schedule = id, error = %e, "定时任务运行失败"),
    }
    let list = app.schedules().record(id, run);
    save_runs(app, id, &list).await;
    result
}

/// 存下一条定时任务的运行记录，叫各端重拉定时任务表（D-52）。
async fn save_runs(app: &App, id: &str, list: &VecDeque<LastRun>) {
    if let Ok(v) = serde_json::to_value(list)
        && let Err(e) = app.runtime.store().put_setting(runs_key(id), v).await
    {
        tracing::warn!(schedule = id, error = %e, "定时任务的运行记录没存上");
    }
    app.runtime.publish(ip_runtime::RuntimeEvent::SchedulesChanged);
}

/// 看着定时任务开的这段对话的第一轮：做完或被人叫停就不管了；失败了等一会儿再叫员工接着做，
/// 最多 `retries` 次，第 n 次前等 `base × 2^(n-1)`。都失败了把这次运行改记成失败、发一条要人处理的通知。
/// 重试期间这段对话的失败不通知（[`crate::notify::Notifier::quiet`]），结束时撤掉。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn watch_retries(
    app: App,
    id: String,
    agent: AgentId,
    thread: ThreadId,
    retries: u32,
    escalate: bool,
    base: Duration,
    mut events: tokio::sync::broadcast::Receiver<ip_runtime::RuntimeEvent>,
) {
    use ip_runtime::RuntimeEvent;
    use tokio::sync::broadcast::error::RecvError;
    let mut closing = app.closing.subscribe();
    let mut failures = 0u32;
    let failed: Option<String> = loop {
        let event = tokio::select! {
            e = events.recv() => e,
            _ = closing.wait_for(|c| *c) => break None,
        };
        match event {
            Ok(
                RuntimeEvent::TurnFinished {
                    agent_id, thread_id, ..
                }
                | RuntimeEvent::TurnCancelled {
                    agent_id, thread_id, ..
                },
            ) if agent_id == agent && thread_id == thread => break None,
            Ok(RuntimeEvent::TurnFailed {
                agent_id,
                thread_id,
                error,
            }) if agent_id == agent && thread_id == thread => {
                if failures >= retries {
                    break Some(error);
                }
                failures += 1;
                let wait = base.saturating_mul(1 << (failures - 1).min(16));
                tracing::warn!(schedule = %id, attempt = failures, error = %error, wait_secs = wait.as_secs(), "定时任务这一轮失败，稍后重试");
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    _ = closing.wait_for(|c| *c) => break None,
                }
                if let Err(e) = app.runtime.dispatch(&agent, thread.clone(), escalate).await {
                    break Some(e.to_string());
                }
            }
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => break None,
        }
    };
    app.notifier.unquiet(&thread);
    let Some(error) = failed else { return };
    let first_line = error.lines().next().unwrap_or_default().to_string();
    let detail = format!("重试 {retries} 次仍失败：{first_line}");
    tracing::warn!(schedule = %id, error = %error, "定时任务重试后仍失败，通知人");
    if let Some(list) = app.schedules().mark_failed(&id, &thread, detail.clone()) {
        save_runs(&app, &id, &list).await;
    }
    let role = app.runtime.agents().into_iter().find(|a| a.id == agent).map(|a| a.role);
    app.notifier.alert(crate::notify::Alert {
        kind: crate::notify::AlertKind::Failed,
        level: crate::notify::AlertLevel::NeedsMe,
        title: format!("定时任务·{id} 重试 {retries} 次仍失败"),
        body: crate::notify::preview(&first_line),
        tag: format!("thread:{thread}"),
        thread_id: Some(thread),
        role_id: role,
        at_ms: now_ms(),
        node: None,
    });
}

#[cfg(test)]
pub(crate) async fn send_for_test(app: &App, spec: &ScheduleSpec, thread: ThreadId) -> Result<SendResult, String> {
    send(app, spec, thread).await
}

/// 测试里记一次开了 `thread` 的运行，好让重试失败时有记录可改。
#[cfg(test)]
pub(crate) fn record_for_test(app: &App, id: &str, thread: &ThreadId) {
    app.schedules().record(
        id,
        LastRun {
            at_ms: now_ms(),
            ok: true,
            detail: String::new(),
            thread_id: Some(thread.clone()),
            duration_ms: None,
            running: false,
        },
    );
}

async fn send(app: &App, spec: &ScheduleSpec, thread: ThreadId) -> Result<SendResult, String> {
    let author = format!("定时任务·{}", spec.id);
    let Some(to) = &spec.to else {
        return crate::work::send(app, None, None, spec.text.clone(), author).await;
    };
    let rt = &app.runtime;
    let agent: AgentId = match &to.agent {
        Some(a) => a.clone(),
        None => rt
            .least_busy(&to.role)
            .ok_or_else(|| format!("岗位 {} 没有员工", to.role))?,
    };
    let message = rt
        .send_with(&agent, thread, Author::human(author), spec.text.clone(), to.escalate)
        .await
        .map_err(|e| e.to_string())?;
    Ok(SendResult {
        message,
        agent_id: Some(agent),
        decision: None,
        approval_id: None,
    })
}

/// 后台调度：到点运行，服务关闭时退出。在线改了定时任务（D-46）时被叫醒，按新表从现在起重算下次运行时间。
pub(crate) fn spawn(app: App) {
    tokio::spawn(async move {
        let mut closing = app.closing.subscribe();
        let mut table = app.schedules();
        let mut next = table.plan(now_ms());
        loop {
            let current = app.schedules();
            if !std::sync::Arc::ptr_eq(&current, &table) {
                table = current;
                next = table.plan(now_ms());
            }
            let now = now_ms();
            for (id, slot) in &mut next {
                if slot.is_some_and(|t| t <= now) {
                    let _ = run(&app, id).await;
                    *slot = table.next_for(id, now);
                }
            }
            // 最多睡一分钟就重新看一次时钟，系统时间被调整时也不会错过太久。
            let wake = next.iter().filter_map(|(_, t)| *t).min();
            let wait = wake.map_or(60_000, |t| (t - now_ms()).clamp(0, 60_000));
            tokio::select! {
                () = tokio::time::sleep(Duration::from_millis(wait.unsigned_abs())) => {}
                () = app.schedules_changed.notified() => {}
                _ = closing.wait_for(|c| *c) => return,
            }
        }
    });
}

// ---------- cron ----------

/// 解析好的五段 cron。每段是允许值的位图。
#[derive(Clone, Debug, PartialEq)]
pub struct Cron {
    minute: u64,
    hour: u64,
    dom: u64,
    month: u64,
    dow: u64,
    /// 日和周都限定时，两者满足其一即可（标准 cron 的规则）。
    dom_any: bool,
    dow_any: bool,
}

impl Cron {
    pub fn parse(text: &str) -> Result<Self, String> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(format!("要五段（分 时 日 月 周），这里有 {} 段", fields.len()));
        }
        let mut dow = field(fields[4], 0, 7, "周")?;
        if dow & (1 << 7) != 0 {
            dow |= 1; // 7 也是周日
        }
        Ok(Self {
            minute: field(fields[0], 0, 59, "分")?,
            hour: field(fields[1], 0, 23, "时")?,
            dom: field(fields[2], 1, 31, "日")?,
            month: field(fields[3], 1, 12, "月")?,
            dow: dow & 0x7f,
            dom_any: fields[2] == "*",
            dow_any: fields[4] == "*",
        })
    }

    fn day_matches(&self, d: i64, wd: i64) -> bool {
        let dom = self.dom & (1 << d) != 0;
        let dow = self.dow & (1 << wd) != 0;
        match (self.dom_any, self.dow_any) {
            (false, false) => dom || dow,
            _ => dom && dow,
        }
    }

    /// `after_ms` 之后（不含）第一个命中的整分钟，`offset_min` 是时区相对 UTC 的分钟数。
    /// 四年内都不命中（比如 2 月 30 日）时返回 None。
    pub fn next_after(&self, after_ms: i64, offset_min: i64) -> Option<i64> {
        let mut m = after_ms.div_euclid(60_000) + 1 + offset_min; // 本地时间的分钟序号
        let limit = m + 4 * 366 * 1440;
        while m < limit {
            let day = m.div_euclid(1440);
            let (y, mo, d) = civil_from_days(day);
            if self.month & (1 << mo) == 0 {
                let (ny, nm) = if mo == 12 { (y + 1, 1) } else { (y, mo + 1) };
                m = days_from_civil(ny, nm, 1) * 1440;
                continue;
            }
            let wd = (day + 4).rem_euclid(7); // 1970-01-01 是周四
            if !self.day_matches(d, wd) {
                m = (day + 1) * 1440;
                continue;
            }
            let minute_of_day = m.rem_euclid(1440);
            if self.hour & (1 << (minute_of_day / 60)) == 0 {
                m = day * 1440 + (minute_of_day / 60 + 1) * 60;
                continue;
            }
            if self.minute & (1 << (minute_of_day % 60)) == 0 {
                m += 1;
                continue;
            }
            return Some((m - offset_min) * 60_000);
        }
        None
    }
}

fn field(text: &str, lo: u32, hi: u32, name: &str) -> Result<u64, String> {
    let bad = || format!("{name}字段 `{text}` 无法识别");
    let mut bits = 0u64;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (r, s.parse::<u32>().ok().filter(|s| *s > 0).ok_or_else(bad)?),
            None => (part, 1),
        };
        let (a, b) = if range == "*" {
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            (a.parse().map_err(|_| bad())?, b.parse().map_err(|_| bad())?)
        } else {
            let v: u32 = range.parse().map_err(|_| bad())?;
            // `5/15` 表示从 5 开始每 15 个。
            if part.contains('/') { (v, hi) } else { (v, v) }
        };
        if a < lo || b > hi || a > b {
            return Err(format!("{name}字段 `{text}` 超出范围 {lo}-{hi}"));
        }
        let mut v = a;
        while v <= b {
            bits |= 1 << v;
            v += step;
        }
    }
    Ok(bits)
}

/// `+08:00` / `-05:30` / `Z` → 分钟。
pub(crate) fn parse_offset(text: &str) -> Option<i64> {
    let t = text.trim();
    if t == "Z" || t == "UTC" {
        return Some(0);
    }
    let sign = match t.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (h, m) = t[1..].split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 14 && m < 60 && t.len() == 6).then_some(sign * (h * 60 + m))
}

/// Howard Hinnant 的 days_from_civil。
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant 的 civil_from_days。
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UTC 的年月日时分 → 毫秒。
    fn at(y: i64, mo: i64, d: i64, h: i64, mi: i64) -> i64 {
        (days_from_civil(y, mo, d) * 1440 + h * 60 + mi) * 60_000
    }

    #[test]
    fn calendar_round_trips() {
        for day in [-800_000, -1, 0, 11_016, 20_402, 60_000] {
            let (y, m, d) = civil_from_days(day);
            assert_eq!(days_from_civil(y, m, d), day);
        }
        assert_eq!(civil_from_days(20_402), (2025, 11, 10));
    }

    #[test]
    fn next_runs() {
        let c = |s: &str| Cron::parse(s).unwrap();
        let now = at(2026, 11, 10, 9, 30); // 周二 09:30 UTC
        // 每天 09:00 北京时间 = 01:00 UTC，今天已过，下次是明天。
        assert_eq!(c("0 9 * * *").next_after(now, 8 * 60), Some(at(2026, 11, 11, 1, 0)));
        // 每周一 09:00 北京时间。
        assert_eq!(c("0 9 * * 1").next_after(now, 8 * 60), Some(at(2026, 11, 16, 1, 0)));
        // 每 15 分钟；整点时刻本身不算“之后”。
        assert_eq!(c("*/15 * * * *").next_after(now, 0), Some(at(2026, 11, 10, 9, 45)));
        // 工作日 18:30，跨月。
        assert_eq!(
            c("30 18 * * 1-5").next_after(at(2026, 11, 30, 19, 0), 0),
            Some(at(2026, 12, 1, 18, 30))
        );
        // 每月 1 日或周日（日和周都限定时取并集）。
        assert_eq!(c("0 0 1 * 0").next_after(now, 0), Some(at(2026, 11, 15, 0, 0)));
        // 闰年 2 月 29 日；7 也是周日。
        assert_eq!(c("0 0 29 2 *").next_after(now, 0), Some(at(2028, 2, 29, 0, 0)));
        assert_eq!(c("0 12 * * 7"), c("0 12 * * 0"));
        // 负偏移：纽约 08:00（-05:00）= 13:00 UTC。
        assert_eq!(c("0 8 * * *").next_after(now, -300), Some(at(2026, 11, 10, 13, 0)));
        // 永远不会命中。
        assert_eq!(c("0 0 30 2 *").next_after(now, 0), None);
    }

    #[test]
    fn rejects_bad_cron_and_offsets() {
        for bad in [
            "",
            "* * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "a * * * *",
            "5-1 * * * *",
        ] {
            assert!(Cron::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_offset("+08:00"), Some(480));
        assert_eq!(parse_offset("-05:30"), Some(-330));
        assert_eq!(parse_offset("Z"), Some(0));
        for bad in ["08:00", "+8", "+08:60", "+15:00", "+08:00:00"] {
            assert_eq!(parse_offset(bad), None, "{bad}");
        }
    }
}

#[cfg(test)]
mod table_tests {
    use super::*;

    fn spec(id: &str, cron: &str, enabled: bool) -> ScheduleSpec {
        ScheduleSpec {
            id: id.into(),
            description: String::new(),
            cron: cron.into(),
            utc_offset: "+00:00".into(),
            to: None,
            text: "x".into(),
            enabled,
            retries: DEFAULT_RETRIES,
        }
    }

    /// 用时和今日记录（D-48）：按对话最后一轮做完的时刻算，在跑或排队的算运行中；失败的不算进中位数。
    #[test]
    fn views_fill_durations_and_today_runs() {
        let table = Schedules::new(vec![spec("a", "0 9 * * *", true)], &OrgSpec::default(), &[]).unwrap();
        let day = 20_000 * 86_400_000_i64; // 某天 UTC 零点
        let now = day + 10 * 3_600_000;
        let run = |at_ms: i64, ok: bool, thread: &str| LastRun {
            at_ms,
            ok,
            detail: String::new(),
            thread_id: Some(ThreadId::from(thread)),
            duration_ms: None,
            running: false,
        };
        table.record("a", run(day - 3_600_000, true, "y1")); // 昨天
        table.record("a", run(day + 3_600_000, true, "t1"));
        table.record("a", run(day + 2 * 3_600_000, false, "bad"));
        table.record("a", run(day + 3 * 3_600_000, true, "t2"));
        table.record("a", run(day + 4 * 3_600_000, true, "t3")); // 还在跑
        let finished = HashMap::from([
            (ThreadId::from("y1"), day - 3_600_000 + 60_000),
            (ThreadId::from("t1"), day + 3_600_000 + 300_000),
            (ThreadId::from("bad"), day + 2 * 3_600_000 + 1),
            (ThreadId::from("t2"), day + 3 * 3_600_000 + 180_000),
            (ThreadId::from("t3"), day + 4 * 3_600_000 + 10),
        ]);
        let busy = std::collections::HashSet::from([ThreadId::from("t3")]);
        let v = &table.views_with(now, &finished, &busy)[0];
        let last = v.last_run.as_ref().unwrap();
        assert!(last.running && last.duration_ms.is_none(), "{last:?}");
        assert_eq!(v.avg_duration_ms, Some(180_000), "1、3、5 分钟取中位数");
        assert_eq!(v.today_runs.len(), 4, "昨天的不算");
        assert_eq!(v.today_runs[2].duration_ms, None, "失败的没有用时");
        // 东八区的今天从 UTC 前一天 16:00 起，昨天 23:00 UTC 那次也算今天。
        let table8 = Schedules::new(
            vec![ScheduleSpec {
                utc_offset: "+08:00".into(),
                ..spec("a", "0 9 * * *", true)
            }],
            &OrgSpec::default(),
            &[],
        )
        .unwrap();
        table8.carry_last_from(&table);
        assert_eq!(table8.views_with(now, &finished, &busy)[0].today_runs.len(), 5);
        assert_eq!(
            table.threads().get(&ThreadId::from("t2")).map(String::as_str),
            Some("a")
        );
    }

    #[test]
    fn day_start_and_median() {
        let day = 20_000 * 86_400_000_i64;
        assert_eq!(day_start(day + 5, 0), day);
        assert_eq!(day_start(day + 17 * 3_600_000, 480), day + 16 * 3_600_000);
        assert_eq!(day_start(day + 3_600_000, -300), day - 19 * 3_600_000);
        assert_eq!(median(&mut []), None);
        assert_eq!(median(&mut [5, 1, 3]), Some(3));
        assert_eq!(median(&mut [4, 1, 3, 2]), Some(2));
    }

    /// 在线改了定时任务（D-46）换表时：还在的带上上次运行记录，删掉的不带；停用的没有下次运行。
    #[test]
    fn new_table_keeps_last_runs_and_plans_from_now() {
        let org = OrgSpec::default();
        let old = Schedules::new(
            vec![spec("a", "0 9 * * *", true), spec("b", "0 9 * * *", true)],
            &org,
            &[],
        )
        .unwrap();
        let run = |at_ms| LastRun {
            at_ms,
            ok: true,
            detail: "已交给 x".into(),
            thread_id: None,
            duration_ms: None,
            running: false,
        };
        old.record("a", run(1));
        old.record("b", run(2));
        let new = Schedules::new(
            vec![spec("a", "*/5 * * * *", true), spec("c", "0 9 * * *", false)],
            &org,
            &[],
        )
        .unwrap();
        new.carry_last_from(&old);
        let views = new.views();
        assert_eq!(views[0].last_run.as_ref().map(|r| r.at_ms), Some(1));
        assert!(views[1].last_run.is_none());
        let plan = new.plan(0);
        assert_eq!(plan[0], ("a".to_string(), Some(5 * 60_000)), "按新的 cron 从现在算");
        assert_eq!(plan[1], ("c".to_string(), None), "停用的没有下次运行");
        assert_eq!(new.next_for("b", 0), None, "删掉的不在新表里");
    }
}
