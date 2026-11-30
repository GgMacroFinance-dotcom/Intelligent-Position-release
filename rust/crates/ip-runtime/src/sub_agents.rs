//! 组长自己派的临时小兵（`docs/ip/m2-spec.md` D-59）：`spawn_sub_agent` 工具、每位组长的上限、任务结项后收起。
//!
//! 建、删员工要改组织（存数据库、整份校验，D-42），这些在 ip-server；运行时经 [`SubAgentHost`] 叫它。
//! 没装 [`SubAgentHost`] 的主机（不是按 ip.yaml 启动的）派不了临时小兵，工具直接报错。

use std::time::Duration;

use ip_core::{Agent, AgentId, Author, Lifecycle, RoleId, ThreadId};
use ip_models::ToolSpec;
use ip_tools::ToolOutput;
use serde::Deserialize;
use serde_json::json;

use crate::engine::BoxFuture;
use crate::{NewTask, Shared};

/// 工具名。
pub const NAME: &str = "spawn_sub_agent";

/// 收起前隔多久看一次小兵闲下来没有（结项后他这一轮还要写完回复）。
const RETIRE_POLL: Duration = Duration::from_millis(100);
/// 收起失败后隔多久再试。
const RETIRE_RETRY: Duration = Duration::from_secs(5);
/// 最多等多久；过了还没收起就留着，等人在 App 里删。
const RETIRE_WAIT: Duration = Duration::from_secs(30 * 60);

/// 组长要派的临时小兵。
#[derive(Clone, Debug)]
pub struct SpawnRequest {
    pub lead: AgentId,
    /// 和组长同一个岗位。
    pub role: RoleId,
    pub name: String,
    pub specialty: String,
}

/// 建、删临时小兵的一方（ip-server 的在线改组织）。
pub trait SubAgentHost: Send + Sync {
    /// 建一个临时小兵（`lead` 是组长、`lifecycle: ephemeral`），回复建好的员工。
    fn spawn(&self, req: SpawnRequest) -> BoxFuture<'_, Result<Agent, String>>;
    /// 把小兵从组织里拿掉。他的对话、任务和轮次记录留着。他在干活时报错，过一会儿再试。
    fn retire(&self, id: AgentId) -> BoxFuture<'_, Result<(), String>>;
}

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: NAME.into(),
        description: "派一个临时小兵做一段子任务：系统在你麾下新建一位同岗位的员工，同时建一个任务派给他。\
                      他做完、受阻或取消时，结果以系统消息写回当前对话，你会被叫回来汇总；任务结项后他自动收起。\
                      每个小兵从零读任务说明、要另花钱，只在子任务能独立做、并行做能省时间时用，小事自己做。\
                      任务说明要写全：他看不到你的对话。他和你用同一个工作目录，交回的报告你直接读；几个小兵要写不同的文件名。\
                      要派几个就接着派完；派完、手上没有别的事就回一句派了谁、各做什么，结束这一轮。\
                      不要用 list_tasks、list_dir、read_file、shell 查进度或等着：他们交回时你会被叫回来。"
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "小兵的名字，比如“CPI 核对兵”"},
                "specialty": {"type": "string", "description": "他的专项职责，一句话"},
                "task_title": {"type": "string"},
                "task_description": {"type": "string", "description": "要他做什么、交回什么、去哪找数据"}
            },
            "required": ["name", "specialty", "task_title"],
            "additionalProperties": false
        }),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    name: String,
    specialty: String,
    task_title: String,
    #[serde(default)]
    task_description: String,
}

/// 执行 `spawn_sub_agent`。`limit` 是这位组长同时最多几个临时小兵。
pub(crate) async fn call(shared: &Shared, me: &Agent, limit: u32, thread: &ThreadId, arguments: &str) -> ToolOutput {
    let args = match serde_json::from_str::<Args>(if arguments.trim().is_empty() { "{}" } else { arguments }) {
        Ok(a) => a,
        Err(e) => return ToolOutput::err(format!("{NAME} 的参数不对：{e}")),
    };
    if me.is_sub_agent() {
        return ToolOutput::err("你是组长麾下的小兵，不能再派小兵（只有两层）；需要帮忙时把任务设为 blocked");
    }
    let (name, specialty, title) = (args.name.trim(), args.specialty.trim(), args.task_title.trim());
    if name.is_empty() || specialty.is_empty() || title.is_empty() {
        return ToolOutput::err("name、specialty、task_title 都不能为空");
    }
    let Some(host) = shared.sub_agent_host() else {
        return ToolOutput::err("这台主机不能在线改组织，派不了临时小兵；请自己做，或用 create_task 派给同事");
    };
    let active = shared.temporary_sub_agents(&me.id);
    if active.len() >= limit as usize {
        return ToolOutput::err(format!(
            "你麾下已经有 {} 个临时小兵（{}），上限 {limit} 个；等他们做完再派，或自己做",
            active.len(),
            active.join("、")
        ));
    }
    let sub = match host
        .spawn(SpawnRequest {
            lead: me.id.clone(),
            role: me.role.clone(),
            name: name.to_string(),
            specialty: specialty.to_string(),
        })
        .await
    {
        Ok(sub) => sub,
        Err(e) => return ToolOutput::err(format!("没能建小兵：{e}")),
    };
    let new = NewTask {
        title: title.to_string(),
        description: args.task_description,
        assignee: Some(sub.id.clone()),
        origin_thread_id: Some(thread.clone()),
        ..NewTask::default()
    };
    let by = Author::Agent {
        agent_id: me.id.clone(),
    };
    match shared.create_task(new, by).await {
        Ok(task) => ToolOutput::ok(format!(
            "已派临时小兵 {}（id: {}），任务 {}「{}」。他做完、受阻或取消时结果会写回这个对话，你会被叫回来；\
             任务结项后他自动收起。不用查进度、不用等：还要派的接着派，派完手上没有别的事就结束这一轮。",
            sub.name, sub.id, task.id, task.title
        )),
        Err(e) => {
            // 任务没建成：小兵也不要了。
            if let Err(why) = host.retire(sub.id.clone()).await {
                tracing::warn!(agent = %sub.id, %why, "任务没建成，收起临时小兵也失败了");
            }
            ToolOutput::err(e.to_string())
        }
    }
}

impl Shared {
    pub(crate) fn sub_agent_host(&self) -> Option<std::sync::Arc<dyn SubAgentHost>> {
        self.sub_agent_host.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// 这位组长麾下的临时小兵，按 id 排。
    fn temporary_sub_agents(&self, lead: &AgentId) -> Vec<String> {
        let dir = self.directory.read().unwrap_or_else(|p| p.into_inner());
        let mut ids: Vec<String> = dir
            .agents
            .values()
            .filter(|a| a.lead.as_ref() == Some(lead) && a.lifecycle == Lifecycle::Ephemeral)
            .map(|a| a.id.to_string())
            .collect();
        ids.sort();
        ids
    }

    /// 一个任务结项了（done、cancelled）：负责人是临时小兵、手上没有别的没结项的任务时，等他这一轮做完把他收起（D-59）。
    /// 在后台等，不拖住改任务的人。受阻、等验收的任务不算结项，小兵留着等人看。
    pub(crate) fn retire_when_idle(&self, agent: &AgentId) {
        let temporary = {
            let dir = self.directory.read().unwrap_or_else(|p| p.into_inner());
            dir.agents
                .get(agent)
                .is_some_and(|a| a.is_sub_agent() && a.lifecycle == Lifecycle::Ephemeral)
        };
        let Some(host) = self.sub_agent_host().filter(|_| temporary) else {
            return;
        };
        let (store, agents, id) = (self.store.clone(), self.agents.clone(), agent.clone());
        tokio::spawn(async move {
            let deadline = tokio::time::Instant::now() + RETIRE_WAIT;
            loop {
                if tokio::time::Instant::now() > deadline {
                    tracing::warn!(agent = %id, "等了 30 分钟临时小兵还没闲下来，先不收起");
                    return;
                }
                let idle = {
                    let Some(table) = agents.upgrade() else { return };
                    let table = table.read().unwrap_or_else(|p| p.into_inner());
                    let Some(entry) = table.get(&id) else { return };
                    entry.pending.load(std::sync::atomic::Ordering::Relaxed) == 0
                };
                if !idle {
                    tokio::time::sleep(RETIRE_POLL).await;
                    continue;
                }
                // 闲下来时再看一眼：又接了别的没结项的任务就留着，那个任务结项时再收。
                match store.tasks(true, 1000).await {
                    Ok(open)
                        if open
                            .iter()
                            .any(|t| t.assignee.as_ref() == Some(&id) && !t.status.is_closed()) =>
                    {
                        return;
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(agent = %id, error = %e, "收起临时小兵前查任务失败，稍后再试"),
                }
                match host.retire(id.clone()).await {
                    Ok(()) => {
                        tracing::info!(agent = %id, "临时小兵的任务结项了，已收起");
                        return;
                    }
                    Err(why) => {
                        tracing::warn!(agent = %id, %why, "收起临时小兵失败，稍后再试");
                        tokio::time::sleep(RETIRE_RETRY).await;
                    }
                }
            }
        });
    }
}
