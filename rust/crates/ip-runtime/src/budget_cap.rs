//! 岗位预算用满的反馈（`docs/ip/m2-spec.md` D-55，桌面外壳后端适配清单第 4 项第二步）。
//!
//! 员工要调模型时岗位今天的预算已经用满（`check_budget` 拒了），记下这个岗位，推一次
//! `resource_contention`（`kind: role_budget_cap`），列出这个岗位的员工（含小兵），都是 `paused`。
//! 预算又够用时推一次空的 `queue` 清掉：这个岗位又有人能调模型了、岗位改了（在线调高或去掉预算）、
//! 或者换了一天（UTC 0 点到点自己查一次）。`list_resource_contention` 也带上现在用满的岗位。
//!
//! 只记员工自己的轮次被拒；记忆提炼在预算不够时自己让开（`memory/extract.rs`），不算用满。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use ip_core::{AgentId, DEFAULT_IMPORTANCE, Role, RoleId, now_ms};

use crate::gate::{ContentionEntry, ContentionKind, QueueDisposition, ResourceContention, RoleBudget};
use crate::{RuntimeEvent, Shared};

const DAY_MS: i64 = 86_400_000;

/// 现在用满了的岗位。
#[derive(Default)]
pub(crate) struct BudgetCaps {
    caps: Mutex<BTreeMap<RoleId, Cap>>,
    /// 用满的岗位有几个；大多数时候是 0，员工每一步查预算时先看它，不用拿锁。
    count: AtomicUsize,
}

#[derive(Clone)]
struct Cap {
    /// 用满的那天（自 1970-01-01 起的天数，UTC）。
    day: i64,
    since_ms: i64,
    name: String,
    spent: f64,
    limit: f64,
}

impl BudgetCaps {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<RoleId, Cap>> {
        self.caps.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn set_count(&self, caps: &BTreeMap<RoleId, Cap>) {
        self.count.store(caps.len(), Ordering::Release);
    }
}

fn today() -> i64 {
    now_ms().div_euclid(DAY_MS)
}

/// 员工的一步被岗位预算拒了：第一次时记下这个岗位、推反馈，并在下一个 UTC 0 点再查一次。
pub(crate) fn capped(shared: &Arc<Shared>, role: &Role, spent: f64, limit: f64) {
    capped_on(shared, role, spent, limit, today());
}

/// 同 [`capped`]，记在 `day` 那天（测试里拨日子用）。
pub(crate) fn capped_on(shared: &Arc<Shared>, role: &Role, spent: f64, limit: f64, day: i64) {
    {
        let mut caps = shared.budget_caps.lock();
        if caps.get(&role.id).is_some_and(|c| c.day == day) {
            return;
        }
        caps.insert(
            role.id.clone(),
            Cap {
                day,
                since_ms: now_ms(),
                name: role.display_name().to_string(),
                spent,
                limit,
            },
        );
        shared.budget_caps.set_count(&caps);
    }
    tracing::warn!(role = %role.id, spent, limit, "岗位今天的预算用满了");
    shared.publish_budget_cap(&role.id);
    // 到下一个 UTC 0 点自己查一次，没人再找这个岗位干活时反馈也会消失。
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        let weak: Weak<Shared> = Arc::downgrade(shared);
        let wait = (day + 1) * DAY_MS - now_ms() + 1_000;
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(wait.max(0) as u64)).await;
            if let Some(shared) = weak.upgrade() {
                shared.recheck_budget_caps().await;
            }
        });
    }
}

impl Shared {
    /// 这个岗位又能调模型了：用满过的话清掉反馈。
    pub(crate) fn budget_available(&self, role: &RoleId) {
        if self.budget_caps.count.load(Ordering::Acquire) == 0 {
            return;
        }
        let removed = {
            let mut caps = self.budget_caps.lock();
            let removed = caps.remove(role).is_some();
            self.budget_caps.set_count(&caps);
            removed
        };
        if removed {
            self.publish_budget_cap(role);
        }
    }

    /// 用满的岗位还用满吗：换了一天、岗位没了或去掉了预算、预算调高到够用的，清掉。
    pub(crate) async fn recheck_budget_caps(&self) {
        let capped: Vec<(RoleId, i64)> = self
            .budget_caps
            .lock()
            .iter()
            .map(|(r, c)| (r.clone(), c.day))
            .collect();
        let day = today();
        for (role, cap_day) in capped {
            let limit = self
                .directory
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .roles
                .get(&role)
                .and_then(|r| r.budget_per_day_usd);
            let still = match limit {
                Some(limit) if cap_day == day => match self.ledger.spent(&self.store, &role).await {
                    Ok(spent) => spent >= limit,
                    // 账本读不出来时先留着，下一次有人干活时再看。
                    Err(_) => true,
                },
                _ => false,
            };
            if !still {
                self.budget_available(&role);
            }
        }
    }

    /// 现在用满了的岗位的反馈，按岗位 id 排。
    pub(crate) fn budget_contention(&self) -> Vec<ResourceContention> {
        if self.budget_caps.count.load(Ordering::Acquire) == 0 {
            return Vec::new();
        }
        let caps: Vec<(RoleId, Cap)> = self
            .budget_caps
            .lock()
            .iter()
            .map(|(r, c)| (r.clone(), c.clone()))
            .collect();
        caps.into_iter()
            .map(|(role, cap)| self.budget_snapshot(&role, Some(&cap)))
            .collect()
    }

    /// 推一次这个岗位的反馈：还用满着就列出员工，清掉了就推空的 `queue`。
    pub(crate) fn publish_budget_cap(&self, role: &RoleId) {
        let cap = self.budget_caps.lock().get(role).cloned();
        let contention = self.budget_snapshot(role, cap.as_ref());
        self.emit(RuntimeEvent::ResourceContention { contention });
    }

    /// 人调了重要度：用满的岗位按新的重要度再列一次。
    pub(crate) fn republish_budget_caps(&self) {
        for contention in self.budget_contention() {
            self.emit(RuntimeEvent::ResourceContention { contention });
        }
    }

    fn budget_snapshot(&self, role: &RoleId, cap: Option<&Cap>) -> ResourceContention {
        let Some(cap) = cap else {
            return ResourceContention {
                kind: ContentionKind::RoleBudgetCap,
                endpoint: role.to_string(),
                capacity: 0,
                occurred_at_ms: now_ms(),
                summary: String::new(),
                queue: Vec::new(),
                budget: None,
            };
        };
        // 这个岗位的员工（含小兵）：重要度高的在前，一样时按 id。
        let mut agents: Vec<(AgentId, f64)> = self
            .agents
            .upgrade()
            .map(|table| {
                table
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .values()
                    .filter(|e| &e.agent.role == role)
                    .map(|e| e.agent.id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .into_iter()
            .map(|id| {
                let importance = self.importance.manual(&id).unwrap_or(DEFAULT_IMPORTANCE);
                (id, importance)
            })
            .collect();
        agents.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.as_str().cmp(b.0.as_str())));
        let queue = agents
            .into_iter()
            .enumerate()
            .map(|(i, (agent_id, effective_importance))| ContentionEntry {
                agent_id,
                rank: u32::try_from(i + 1).unwrap_or(u32::MAX),
                effective_importance,
                disposition: QueueDisposition::Paused,
                waiting_behind_agent_id: None,
                reason: "岗位今天的预算用满了，UTC 0 点后恢复".into(),
            })
            .collect::<Vec<_>>();
        ResourceContention {
            kind: ContentionKind::RoleBudgetCap,
            endpoint: role.to_string(),
            capacity: 0,
            occurred_at_ms: cap.since_ms,
            summary: format!(
                "岗位「{}」今天的预算用满了（已用 ${:.4}，上限 ${:.2}），这个岗位的员工停下了，UTC 0 点后恢复；急用可以调高预算",
                cap.name, cap.spent, cap.limit
            ),
            queue,
            budget: Some(RoleBudget {
                role_id: role.clone(),
                spent_usd: cap.spent,
                limit_usd: cap.limit,
            }),
        }
    }
}
