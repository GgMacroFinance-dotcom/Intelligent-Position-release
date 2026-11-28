//! 对话列表（`docs/ip/m2-spec.md` D-51）：标出每个对话从哪来，默认不带小兵的对话。
//!
//! 小兵做任务开的对话很多，混在列表里会把人自己的对话冲掉。存储按员工 id 筛（筛完再取前 `limit` 个），
//! 是不是任务对话由存储查，是不是定时任务开的、最后回复的是不是小兵由这里按内存里的表补上。

use std::collections::HashSet;

use ip_core::AgentId;
use ip_store::{ThreadFilter, ThreadKind, ThreadSummary};

use crate::App;

/// `list_threads`：给了 `agent` 只要这位员工的（小兵也行）；没给时 `include_sub_agents` 不是 true 就去掉小兵的对话。
pub async fn list(
    app: &App,
    limit: usize,
    agent: Option<AgentId>,
    include_sub_agents: bool,
) -> Result<Vec<ThreadSummary>, String> {
    let rt = &app.runtime;
    let subs: HashSet<AgentId> = rt
        .agents()
        .into_iter()
        .filter(|a| a.is_sub_agent())
        .map(|a| a.id)
        .collect();
    let filter = ThreadFilter {
        exclude_agents: if agent.is_some() || include_sub_agents {
            Vec::new()
        } else {
            subs.iter().cloned().collect()
        },
        agent,
    };
    let mut threads = rt
        .store()
        .threads_where(limit, &filter)
        .await
        .map_err(|e| e.to_string())?;
    let scheduled = app.schedules().threads();
    for t in &mut threads {
        if t.last_agent_id.as_ref().is_some_and(|a| subs.contains(a)) {
            t.kind = ThreadKind::SubAgent;
        } else if scheduled.contains_key(&t.thread_id) {
            t.kind = ThreadKind::Schedule;
        }
    }
    Ok(threads)
}
