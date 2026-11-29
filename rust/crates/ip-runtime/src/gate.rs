//! 模型端点满了时谁先用（`docs/ip/m2-spec.md` D-47，桌面外壳后端适配清单第 4 项）。
//!
//! 每个模型端点有并发上限（ip.yaml `endpoints.<名字>.max_concurrency`，默认 16）。员工调模型
//! （每一步，和压缩上下文）先在这里拿一个位置：没满直接过；满了排队，空出一个位置时按这个顺序放下一位：
//! 1. 协调岗位的员工（星图上的太阳）：派活的人等着，别人手上的活也接不上；
//! 2. 已经等了 [`STARVE_AFTER`] 的，按先来后到：重要度低的也不会一直等下去；
//! 3. 重要度高的：人在星图上调的星球大小，没调过的按 [`DEFAULT_IMPORTANCE`] 算；
//! 4. 先来后到。
//!
//! 放行顺序在空出位置那一刻按当时的重要度算，人在排队中途调大星球，下一个位置就先给他。
//! 排队的人有变化（有人开始等、被放行、不等了）时推 `resource_contention`，排完了再推一次空的队伍。
//!
//! 别的地方调模型（语义分派、记忆提炼）不经过这里，照旧只受端点自己按先来后到的上限管；
//! 外部引擎（Codex 等）不调这些端点，也不经过这里。

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use ip_core::{AgentId, DEFAULT_IMPORTANCE, now_ms};
use serde::Serialize;
use tokio::sync::{broadcast, oneshot};

use crate::RuntimeEvent;

/// 等了这么久的排到重要度前面。
pub const STARVE_AFTER: Duration = Duration::from_secs(120);
/// 一次快照最多列几位正在用的、几位排队的；队伍再长只在 `summary` 里写总数，免得事件太大。
pub const MAX_LISTED: usize = 32;

/// 一次资源争用（`resource_contention` 事件、`list_resource_contention` 的回复）。
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ResourceContention {
    pub kind: ContentionKind,
    /// 争的是哪一份资源，App 按它区分来源：`concurrency_cap` 时是模型端点（ip.yaml `endpoints` 里的名字），
    /// `role_budget_cap` 时是岗位 id（D-55）。
    pub endpoint: String,
    /// 端点同时在途的上限；`role_budget_cap` 时是 0。
    pub capacity: u32,
    #[ts(type = "number")]
    pub occurred_at_ms: i64,
    /// 一句话说明，App 直接给人看。
    pub summary: String,
    /// 先列正在用的（`prioritized`，按拿到位置的先后），再按放行顺序列排队的（`queued`），
    /// 各最多 [`MAX_LISTED`] 位；岗位预算用满时是这个岗位停下的员工（`paused`）。空的表示这份资源不挤了。
    pub queue: Vec<ContentionEntry>,
    /// 岗位预算用满（`role_budget_cap`，D-55）、预算紧张退回默认模型（`budget_downgrade`，D-62）时的账：
    /// 哪个岗位、用了多少、上限多少。别的种类不带。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub budget: Option<RoleBudget>,
}

/// 岗位预算用满时的账（D-55）。
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct RoleBudget {
    pub role_id: ip_core::RoleId,
    pub spent_usd: f64,
    pub limit_usd: f64,
}

/// 争的是什么。共享预算、共享工具以后再加。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ContentionKind {
    /// 模型端点的并发上限（D-47）。
    ConcurrencyCap,
    /// 岗位今天的预算用满了，这个岗位的员工停下（D-55）。
    RoleBudgetCap,
    /// 模型端点限流了（429），员工等着自动重试（D-62）。`endpoint` 是端点名。
    RateLimited,
    /// 岗位预算紧张，要升级的这一轮退回默认模型（D-62）。`endpoint` 是岗位 id。
    BudgetDowngrade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum QueueDisposition {
    /// 正在用。
    Prioritized,
    /// 在排队。
    Queued,
    /// 停着：岗位预算用满了（D-55）。
    Paused,
    /// 等着重试：端点限流了（D-62）。
    Retrying,
    /// 这一轮退回默认模型：岗位预算紧张（D-62）。
    Downgraded,
}

/// 队伍里的一位员工。
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ContentionEntry {
    pub agent_id: AgentId,
    /// 排第几（从 1 起）：正在用的按拿到位置的先后，排队的接在后面按放行顺序。列不下的也算在内。
    pub rank: u32,
    /// 排队时用的重要度（0..1），人没调过的是 0.5。
    pub effective_importance: f64,
    pub disposition: QueueDisposition,
    /// 排在谁后面：排队的人前面那一位；第一个排队的、正在用的没有。
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_behind_agent_id: Option<AgentId>,
    /// 为什么排在这里。
    pub reason: String,
}

/// 人调过的重要度，运行时各处共用。没调过的员工不在表里。
#[derive(Default)]
pub struct Importance(RwLock<HashMap<AgentId, f64>>);

impl Importance {
    pub fn replace(&self, map: HashMap<AgentId, f64>) {
        *self.0.write().unwrap_or_else(|p| p.into_inner()) = map;
    }

    /// 人调过的重要度；没调过是 `None`。
    pub fn manual(&self, agent: &AgentId) -> Option<f64> {
        self.0.read().unwrap_or_else(|p| p.into_inner()).get(agent).copied()
    }

    fn effective(map: &HashMap<AgentId, f64>, agent: &AgentId) -> f64 {
        map.get(agent).copied().unwrap_or(DEFAULT_IMPORTANCE)
    }
}

/// 所有端点的队伍，按端点名懒建。
pub(crate) struct Gates {
    gates: Mutex<BTreeMap<String, Arc<Gate>>>,
    importance: Arc<Importance>,
    events: broadcast::Sender<RuntimeEvent>,
}

impl Gates {
    pub fn new(importance: Arc<Importance>, events: broadcast::Sender<RuntimeEvent>) -> Self {
        Self {
            gates: Mutex::default(),
            importance,
            events,
        }
    }

    /// 这个端点的队伍。端点的上限启动后不变，第一次用时建好。
    pub fn get(&self, endpoint: &str, capacity: usize) -> Arc<Gate> {
        let mut gates = self.gates.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(gate) = gates.get(endpoint) {
            return Arc::clone(gate);
        }
        let gate = Arc::new(Gate::new(
            endpoint,
            capacity,
            STARVE_AFTER,
            Arc::clone(&self.importance),
            self.events.clone(),
        ));
        gates.insert(endpoint.to_string(), Arc::clone(&gate));
        gate
    }

    /// 现在有人在排队的端点，按端点名排。
    pub fn contended(&self) -> Vec<ResourceContention> {
        let gates: Vec<Arc<Gate>> = self
            .gates
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .cloned()
            .collect();
        gates.iter().filter_map(|g| g.contention()).collect()
    }

    /// 重要度改了：有人在排队的端点按新的顺序再推一次。
    pub fn republish(&self) {
        for contention in self.contended() {
            let _ = self.events.send(RuntimeEvent::ResourceContention { contention });
        }
    }
}

/// 一个端点的队伍。
pub struct Gate {
    endpoint: String,
    capacity: usize,
    starve_after: Duration,
    importance: Arc<Importance>,
    events: broadcast::Sender<RuntimeEvent>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    next_ticket: u64,
    /// 正在用的，按拿到位置的先后。
    running: Vec<Holder>,
    /// 排队的，按来的先后；放行顺序在 [`Gate::order`] 里算。
    waiting: Vec<Waiter>,
}

struct Holder {
    ticket: u64,
    agent: AgentId,
}

/// 放行顺序的排序键，小的先放：协调员 → 等太久的（之间先来后到）→ 重要度高的 → 先来后到。
struct Key {
    coordinator: bool,
    starved: bool,
    importance: f64,
    ticket: u64,
}

impl Key {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .coordinator
            .cmp(&self.coordinator)
            .then_with(|| other.starved.cmp(&self.starved))
            .then_with(|| {
                if self.starved && other.starved {
                    Ordering::Equal
                } else {
                    other.importance.total_cmp(&self.importance)
                }
            })
            .then(self.ticket.cmp(&other.ticket))
    }
}

struct Waiter {
    ticket: u64,
    agent: AgentId,
    coordinator: bool,
    since: Instant,
    wake: Option<oneshot::Sender<()>>,
}

/// 拿到的位置，丢掉时还回去、放下一位。排队中途丢掉（这一轮被取消）也一样：从队伍里拿掉。
pub struct Permit {
    gate: Arc<Gate>,
    ticket: u64,
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.gate.release(self.ticket);
    }
}

impl Gate {
    /// `starve_after` 平时用 [`STARVE_AFTER`]，测试里可以调短。
    pub fn new(
        endpoint: &str,
        capacity: usize,
        starve_after: Duration,
        importance: Arc<Importance>,
        events: broadcast::Sender<RuntimeEvent>,
    ) -> Self {
        Self {
            endpoint: endpoint.to_string(),
            capacity: capacity.max(1),
            starve_after,
            importance,
            events,
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 拿一个位置；满了就排队等。`coordinator` 是协调岗位的员工，空出位置先给他。
    /// 排队时 `self` 要是 `Arc`：放行的那位还位置时要找得到这支队伍。
    pub async fn acquire(self: &Arc<Self>, agent: &AgentId, coordinator: bool) -> Permit {
        let (permit, wait, snapshot) = {
            let mut st = self.lock();
            let ticket = st.next_ticket;
            st.next_ticket += 1;
            let permit = Permit {
                gate: Arc::clone(self),
                ticket,
            };
            // 有人在排队时一定是满的（空出位置会立即放行排队的人），新来的不能插队。
            if st.waiting.is_empty() && st.running.len() < self.capacity {
                st.running.push(Holder {
                    ticket,
                    agent: agent.clone(),
                });
                return permit;
            }
            let (wake, wait) = oneshot::channel();
            st.waiting.push(Waiter {
                ticket,
                agent: agent.clone(),
                coordinator,
                since: Instant::now(),
                wake: Some(wake),
            });
            let snapshot = self.snapshot(&st);
            (permit, wait, snapshot)
        };
        self.publish(snapshot);
        // 发送端只在放行时用掉；队伍不会先于 permit 消失。
        let _ = wait.await;
        permit
    }

    fn release(&self, ticket: u64) {
        let snapshot = {
            let mut st = self.lock();
            let mut changed = false;
            if let Some(i) = st.waiting.iter().position(|w| w.ticket == ticket) {
                st.waiting.remove(i);
                changed = true;
            } else if let Some(i) = st.running.iter().position(|h| h.ticket == ticket) {
                st.running.remove(i);
            } else {
                return;
            }
            while st.running.len() < self.capacity && !st.waiting.is_empty() {
                let next = self.next_index(&st);
                let mut waiter = st.waiting.remove(next);
                st.running.push(Holder {
                    ticket: waiter.ticket,
                    agent: waiter.agent.clone(),
                });
                // 对方已经不等了也没关系：它的 permit 丢掉时会从 running 里拿掉。
                if let Some(wake) = waiter.wake.take() {
                    let _ = wake.send(());
                }
                changed = true;
            }
            changed.then(|| self.snapshot(&st))
        };
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
    }

    /// 每位排队的人的排序键，和他在 `waiting` 里的下标。重要度和时间各取一次，比较时不再查表。
    fn keys(&self, st: &State) -> Vec<(Key, usize)> {
        let map = self.importance.0.read().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        st.waiting
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let key = Key {
                    coordinator: w.coordinator,
                    starved: now.duration_since(w.since) >= self.starve_after,
                    importance: Importance::effective(&map, &w.agent),
                    ticket: w.ticket,
                };
                (key, i)
            })
            .collect()
    }

    /// 下一个放谁：`waiting` 的下标。只挑最前面的一位，不用整个排序。
    fn next_index(&self, st: &State) -> usize {
        self.keys(st)
            .into_iter()
            .min_by(|a, b| a.0.cmp(&b.0))
            .map_or(0, |(_, i)| i)
    }

    /// 排队的人的放行顺序：`waiting` 的下标，第一个先放。
    fn order(&self, st: &State) -> Vec<usize> {
        let mut keys = self.keys(st);
        keys.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        keys.into_iter().map(|(_, i)| i).collect()
    }

    /// 有人排队时的样子；没人排队时 `queue` 是空的。
    fn snapshot(&self, st: &State) -> ResourceContention {
        let mut queue = Vec::new();
        if !st.waiting.is_empty() {
            let order = self.order(st);
            let map = self.importance.0.read().unwrap_or_else(|p| p.into_inner());
            let now = Instant::now();
            let rank = |i: usize| u32::try_from(i + 1).unwrap_or(u32::MAX);
            for (i, h) in st.running.iter().take(MAX_LISTED).enumerate() {
                queue.push(ContentionEntry {
                    agent_id: h.agent.clone(),
                    rank: rank(i),
                    effective_importance: Importance::effective(&map, &h.agent),
                    disposition: QueueDisposition::Prioritized,
                    waiting_behind_agent_id: None,
                    reason: format!("正在用 {}", self.endpoint),
                });
            }
            let mut ahead: Option<&AgentId> = None;
            for (pos, i) in order.into_iter().take(MAX_LISTED).enumerate() {
                let w = &st.waiting[i];
                let importance = Importance::effective(&map, &w.agent);
                let waited = now.duration_since(w.since);
                let reason = if w.coordinator {
                    "协调员，空出位置先给他".to_string()
                } else if waited >= self.starve_after {
                    format!("已经等了 {} 秒，排到重要度前面", waited.as_secs())
                } else {
                    format!("重要度 {}%，按重要度排", (importance * 100.0).round())
                };
                queue.push(ContentionEntry {
                    agent_id: w.agent.clone(),
                    rank: rank(st.running.len() + pos),
                    effective_importance: importance,
                    disposition: QueueDisposition::Queued,
                    waiting_behind_agent_id: ahead.cloned(),
                    reason,
                });
                ahead = Some(&w.agent);
            }
        }
        let summary = if queue.is_empty() {
            format!("模型端点 {} 不挤了", self.endpoint)
        } else {
            format!(
                "模型端点 {} 同时最多 {} 个请求，已满，{} 位员工在排队",
                self.endpoint,
                self.capacity,
                st.waiting.len()
            )
        };
        ResourceContention {
            kind: ContentionKind::ConcurrencyCap,
            endpoint: self.endpoint.clone(),
            capacity: u32::try_from(self.capacity).unwrap_or(u32::MAX),
            occurred_at_ms: now_ms(),
            summary,
            queue,
            budget: None,
        }
    }

    /// 有人排队时的样子；没人排队时是 `None`。
    pub fn contention(&self) -> Option<ResourceContention> {
        let st = self.lock();
        (!st.waiting.is_empty()).then(|| self.snapshot(&st))
    }

    fn publish(&self, contention: ResourceContention) {
        let _ = self.events.send(RuntimeEvent::ResourceContention { contention });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate(
        capacity: usize,
        starve_after: Duration,
        importance: &[(&str, f64)],
    ) -> (Arc<Gate>, broadcast::Receiver<RuntimeEvent>) {
        let (events, rx) = broadcast::channel(64);
        let imp = Arc::new(Importance::default());
        imp.replace(importance.iter().map(|(a, v)| (AgentId::from(*a), *v)).collect());
        (Arc::new(Gate::new("fake", capacity, starve_after, imp, events)), rx)
    }

    fn contentions(rx: &mut broadcast::Receiver<RuntimeEvent>) -> Vec<ResourceContention> {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let RuntimeEvent::ResourceContention { contention } = e {
                out.push(contention);
            }
        }
        out
    }

    /// 起一个排队拿位置的任务，拿到后把名字记进 `got` 并一直占着，直到 `hold` 关掉。
    fn queue_up(
        gate: &Arc<Gate>,
        agent: &'static str,
        coordinator: bool,
        got: &Arc<Mutex<Vec<&'static str>>>,
    ) -> (tokio::task::JoinHandle<()>, oneshot::Sender<()>) {
        let (hold, held) = oneshot::channel::<()>();
        let (gate, got) = (Arc::clone(gate), Arc::clone(got));
        let task = tokio::spawn(async move {
            let _permit = gate.acquire(&AgentId::from(agent), coordinator).await;
            got.lock().unwrap().push(agent);
            let _ = held.await;
        });
        (task, hold)
    }

    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn not_full_goes_straight_through_without_events() {
        let (gate, mut rx) = gate(2, STARVE_AFTER, &[]);
        let a = gate.acquire(&"a".into(), false).await;
        let b = gate.acquire(&"b".into(), false).await;
        drop((a, b));
        assert!(contentions(&mut rx).is_empty());
        assert!(gate.contention().is_none());
    }

    #[tokio::test]
    async fn full_gate_admits_coordinator_then_by_importance_then_fifo() {
        let (gate, mut rx) = gate(1, STARVE_AFTER, &[("hi", 0.9), ("lo", 0.1)]);
        let got = Arc::new(Mutex::new(Vec::new()));
        let first = gate.acquire(&"first".into(), false).await;
        // 来的先后：lo、mid1（没调过，0.5）、hi、mid2（没调过）、sun（协调员）。
        let mut holds = Vec::new();
        for (agent, coord) in [
            ("lo", false),
            ("mid1", false),
            ("hi", false),
            ("mid2", false),
            ("sun", true),
        ] {
            holds.push(queue_up(&gate, agent, coord, &got));
            settle().await;
        }
        let c = gate.contention().expect("有人在排队");
        let order: Vec<&str> = c.queue.iter().map(|e| e.agent_id.as_str()).collect();
        assert_eq!(order, ["first", "sun", "hi", "mid1", "mid2", "lo"]);
        assert_eq!(c.queue[0].disposition, QueueDisposition::Prioritized);
        assert!(c.queue[1..].iter().all(|e| e.disposition == QueueDisposition::Queued));
        assert_eq!(c.queue.iter().map(|e| e.rank).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
        assert_eq!(c.queue[1].waiting_behind_agent_id, None);
        assert_eq!(c.queue[2].waiting_behind_agent_id, Some("sun".into()));
        assert_eq!(c.queue[3].effective_importance, DEFAULT_IMPORTANCE);
        assert!(c.summary.contains("5 位员工在排队"), "{}", c.summary);
        assert_eq!(c.capacity, 1);

        drop(first);
        // 按顺序一个一个放：每次让刚拿到的那位还回去。
        let mut holds: HashMap<&str, oneshot::Sender<()>> = ["lo", "mid1", "hi", "mid2", "sun"]
            .into_iter()
            .zip(holds.into_iter().map(|(_, h)| h))
            .collect();
        for expect in ["sun", "hi", "mid1", "mid2", "lo"] {
            settle().await;
            assert_eq!(got.lock().unwrap().last().copied(), Some(expect));
            drop(holds.remove(expect));
        }
        settle().await;
        let seen = contentions(&mut rx);
        // 5 次有人开始等、5 次放行；最后一次是空队伍。
        assert_eq!(seen.len(), 10);
        assert!(seen.last().unwrap().queue.is_empty());
        assert!(seen.last().unwrap().summary.contains("不挤了"));
        assert!(gate.contention().is_none());
    }

    #[tokio::test]
    async fn importance_is_read_when_a_slot_frees() {
        let (gate, _rx) = gate(1, STARVE_AFTER, &[("a", 0.9), ("b", 0.2)]);
        let got = Arc::new(Mutex::new(Vec::new()));
        let first = gate.acquire(&"first".into(), false).await;
        let (_ta, _ha) = queue_up(&gate, "a", false, &got);
        settle().await;
        let (_tb, _hb) = queue_up(&gate, "b", false, &got);
        settle().await;
        // 排队中途把 b 调大。
        gate.importance
            .replace([("a".into(), 0.9), ("b".into(), 1.0)].into_iter().collect());
        drop(first);
        settle().await;
        assert_eq!(*got.lock().unwrap(), ["b"]);
    }

    #[tokio::test]
    async fn waiting_too_long_goes_ahead_of_importance() {
        let (gate, _rx) = gate(1, Duration::from_millis(50), &[("old", 0.0), ("new", 1.0)]);
        let got = Arc::new(Mutex::new(Vec::new()));
        let first = gate.acquire(&"first".into(), false).await;
        let (_to, _ho) = queue_up(&gate, "old", false, &got);
        settle().await;
        tokio::time::sleep(Duration::from_millis(80)).await;
        let (_tn, _hn) = queue_up(&gate, "new", false, &got);
        settle().await;
        let c = gate.contention().unwrap();
        assert!(c.queue[1].reason.contains("已经等了"), "{}", c.queue[1].reason);
        drop(first);
        settle().await;
        assert_eq!(*got.lock().unwrap(), ["old"]);
    }

    #[tokio::test]
    async fn long_queues_list_only_the_front_but_count_everyone() {
        let (gate, _rx) = gate(1, STARVE_AFTER, &[]);
        let got = Arc::new(Mutex::new(Vec::new()));
        let _first = gate.acquire(&"first".into(), false).await;
        let names: Vec<&'static str> = (0..40)
            .map(|i| &*Box::leak(format!("w{i:02}").into_boxed_str()))
            .collect();
        let mut holds = Vec::new();
        for name in &names {
            holds.push(queue_up(&gate, name, false, &got));
        }
        settle().await;
        let c = gate.contention().unwrap();
        assert_eq!(c.queue.len(), 1 + MAX_LISTED);
        assert!(c.summary.contains("40 位员工在排队"), "{}", c.summary);
        let last = c.queue.last().unwrap();
        assert_eq!(last.rank, 1 + MAX_LISTED as u32);
        assert_eq!(last.agent_id.as_str(), format!("w{:02}", MAX_LISTED - 1));
    }

    #[tokio::test]
    async fn giving_up_while_waiting_leaves_the_queue() {
        let (gate, mut rx) = gate(1, STARVE_AFTER, &[]);
        let got = Arc::new(Mutex::new(Vec::new()));
        let first = gate.acquire(&"first".into(), false).await;
        let (task, _hold) = queue_up(&gate, "quitter", false, &got);
        settle().await;
        assert!(gate.contention().is_some());
        task.abort();
        settle().await;
        assert!(gate.contention().is_none());
        let seen = contentions(&mut rx);
        assert!(seen.last().unwrap().queue.is_empty(), "不等了也推一次空队伍");
        // 位置没漏：还回去以后马上能再拿到。
        drop(first);
        let again = tokio::time::timeout(Duration::from_secs(1), gate.acquire(&"x".into(), false)).await;
        assert!(again.is_ok());
        assert!(got.lock().unwrap().is_empty());
    }
}
