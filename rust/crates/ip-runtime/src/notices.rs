//! 一轮里给人看的两种冲突反馈（`docs/ip/m2-spec.md` D-62，桌面外壳后端适配清单第 4 项）：
//!
//! - **模型端点限流**（`rate_limited`）：端点回 429，模型客户端退避重试前发一条 `RateLimited`，员工这次调用
//!   等着重试时列在这个端点下面（`retrying`），这次调用结束（拿到回复、出错、被叫停）就拿掉。
//! - **预算紧张退回默认模型**（`budget_downgrade`）：这一轮要升级、但岗位今天的预算到了紧张线（D-55）、员工又
//!   保不住升级模型时列在这个岗位下面（`downgraded`），这一轮结束就拿掉。
//!
//! 都走 `resource_contention`：`endpoint` 是端点名（限流）或岗位 id（退回默认模型）。列表变了推一次，空了推一次
//! 空的 `queue` 清掉；`list_resource_contention` 也带上现在的。只改提示，不改花费和质量。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ip_core::{AgentId, DEFAULT_IMPORTANCE, now_ms};

use crate::gate::{ContentionEntry, ContentionKind, QueueDisposition, ResourceContention, RoleBudget};
use crate::{RuntimeEvent, Shared};

/// 现在的提示，按（种类, 端点名或岗位 id）分。
#[derive(Default)]
pub(crate) struct Notices {
    map: Mutex<BTreeMap<(u8, String), Notice>>,
}

#[derive(Clone)]
struct Notice {
    kind: ContentionKind,
    /// 给人看的名字：端点名或岗位显示名。
    title: String,
    capacity: u32,
    changed_ms: i64,
    budget: Option<RoleBudget>,
    /// 员工 → (列上的时刻, 原因)。
    entries: BTreeMap<AgentId, (i64, String)>,
}

fn tag(kind: ContentionKind) -> u8 {
    match kind {
        ContentionKind::ConcurrencyCap => 0,
        ContentionKind::RoleBudgetCap => 1,
        ContentionKind::RateLimited => 2,
        ContentionKind::BudgetDowngrade => 3,
    }
}

/// 一位员工在一条提示里；丢掉时把他拿掉、推一次。
pub(crate) struct NoticeGuard {
    shared: Arc<Shared>,
    key: (u8, String),
    agent: AgentId,
}

impl NoticeGuard {
    /// 换一句原因（比如限流又重试了一次），再推一次。
    pub(crate) fn update(&self, reason: String) {
        {
            let mut map = self.shared.notices.lock();
            let Some(n) = map.get_mut(&self.key) else { return };
            if let Some(e) = n.entries.get_mut(&self.agent) {
                e.1 = reason;
            }
            n.changed_ms = now_ms();
        }
        self.shared.publish_notice(&self.key);
    }
}

impl Drop for NoticeGuard {
    fn drop(&mut self) {
        {
            let mut map = self.shared.notices.lock();
            if let Some(n) = map.get_mut(&self.key) {
                n.entries.remove(&self.agent);
                n.changed_ms = now_ms();
            }
        }
        self.shared.publish_notice(&self.key);
        // 空了的推完再删，免得 list_resource_contention 还列着。
        let mut map = self.shared.notices.lock();
        if map.get(&self.key).is_some_and(|n| n.entries.is_empty()) {
            map.remove(&self.key);
        }
    }
}

impl Notices {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<(u8, String), Notice>> {
        self.map.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// 一条提示里要写的东西。
pub(crate) struct NoticeSpec {
    pub kind: ContentionKind,
    /// 端点名或岗位 id。
    pub key: String,
    pub title: String,
    pub capacity: u32,
    pub budget: Option<RoleBudget>,
}

impl Shared {
    /// 把这位员工列进一条提示，推一次；丢掉返回的守卫时拿掉。
    pub(crate) fn notice(self: &Arc<Self>, spec: NoticeSpec, agent: &AgentId, reason: String) -> NoticeGuard {
        let key = (tag(spec.kind), spec.key);
        {
            let mut map = self.notices.lock();
            let n = map.entry(key.clone()).or_insert_with(|| Notice {
                kind: spec.kind,
                title: spec.title.clone(),
                capacity: spec.capacity,
                changed_ms: now_ms(),
                budget: None,
                entries: BTreeMap::new(),
            });
            n.title = spec.title;
            n.budget = spec.budget;
            n.changed_ms = now_ms();
            n.entries.insert(agent.clone(), (now_ms(), reason));
        }
        self.publish_notice(&key);
        NoticeGuard {
            shared: self.clone(),
            key,
            agent: agent.clone(),
        }
    }

    fn publish_notice(&self, key: &(u8, String)) {
        let notice = self.notices.lock().get(key).cloned();
        if let Some(n) = notice {
            let contention = self.notice_snapshot(&key.1, &n);
            self.emit(RuntimeEvent::ResourceContention { contention });
        }
    }

    /// 现在的提示（`list_resource_contention` 用），空的不列。
    pub(crate) fn notice_contention(&self) -> Vec<ResourceContention> {
        let notices: Vec<(String, Notice)> = self
            .notices
            .lock()
            .iter()
            .filter(|(_, n)| !n.entries.is_empty())
            .map(|(k, n)| (k.1.clone(), n.clone()))
            .collect();
        notices.iter().map(|(key, n)| self.notice_snapshot(key, n)).collect()
    }

    fn notice_snapshot(&self, key: &str, n: &Notice) -> ResourceContention {
        // 先列上的在前。
        let mut entries: Vec<(&AgentId, &(i64, String))> = n.entries.iter().collect();
        entries.sort_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| a.0.as_str().cmp(b.0.as_str())));
        let disposition = match n.kind {
            ContentionKind::BudgetDowngrade => QueueDisposition::Downgraded,
            _ => QueueDisposition::Retrying,
        };
        let queue: Vec<ContentionEntry> = entries
            .into_iter()
            .enumerate()
            .map(|(i, (agent, (_, reason)))| ContentionEntry {
                agent_id: agent.clone(),
                rank: u32::try_from(i + 1).unwrap_or(u32::MAX),
                effective_importance: self.importance.manual(agent).unwrap_or(DEFAULT_IMPORTANCE),
                disposition,
                waiting_behind_agent_id: None,
                reason: reason.clone(),
            })
            .collect();
        let summary = match (n.kind, queue.len()) {
            (_, 0) => String::new(),
            (ContentionKind::BudgetDowngrade, count) => match &n.budget {
                Some(b) => format!(
                    "岗位「{}」今天的预算用到了 {:.0}%（${:.4} / ${:.2}），要升级的轮次只给协调员和重要度高的员工；{count} 位员工这一轮用默认模型",
                    n.title,
                    100.0 * b.spent_usd / b.limit_usd.max(f64::EPSILON),
                    b.spent_usd,
                    b.limit_usd
                ),
                None => format!("岗位「{}」预算紧张，{count} 位员工这一轮用默认模型", n.title),
            },
            (_, count) => format!(
                "模型端点「{}」限流了（返回 429），{count} 位员工等一会儿自动重试",
                n.title
            ),
        };
        ResourceContention {
            kind: n.kind,
            endpoint: key.to_string(),
            capacity: n.capacity,
            occurred_at_ms: n.changed_ms,
            summary,
            queue,
            budget: if n.kind == ContentionKind::BudgetDowngrade {
                n.budget.clone()
            } else {
                None
            },
        }
    }
}
