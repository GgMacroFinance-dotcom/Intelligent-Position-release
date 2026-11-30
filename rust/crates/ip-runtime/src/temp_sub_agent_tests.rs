//! 组长自己派的临时小兵（`docs/ip/m2-spec.md` D-59）：工具开关、上限、建小兵和任务、结项后收起。都用假模型和假的建小兵的一方。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ip_core::{Agent, AgentId, Author, Body, Lifecycle, ModelSlot, Role, TaskStatus, ThreadId};
use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn, ToolCall};
use tokio::sync::broadcast;

use crate::engine::BoxFuture;
use crate::sub_agents::{SpawnRequest, SubAgentHost};
use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent, TaskUpdate};

fn role(spawn: bool, max: Option<u32>) -> Role {
    Role {
        id: "researcher".into(),
        name: None,
        description: "撰写宏观经济研究报告。".into(),
        model: ModelSlot {
            default: "main/m".into(),
            escalate: None,
        },
        budget_per_day_usd: None,
        coordinator: false,
        approve_completion: false,
        report_plan: false,
        spawn_sub_agents: spawn,
        max_sub_agents: max,
        squad_name: None,
    }
}

/// 假的建小兵的一方：直接在运行时里建、删，记下收到的请求。小兵用 `alt` 模型，和组长的脚本分开。
struct FakeHost {
    runtime: Runtime,
    role: Role,
    spawned: Mutex<Vec<SpawnRequest>>,
    retired: Mutex<Vec<AgentId>>,
}

impl SubAgentHost for FakeHost {
    fn spawn(&self, req: SpawnRequest) -> BoxFuture<'_, Result<Agent, String>> {
        Box::pin(async move {
            let n = {
                let mut spawned = self.spawned.lock().unwrap();
                spawned.push(req.clone());
                spawned.len()
            };
            let agent = Agent {
                id: format!("{}-tmp-{n}", req.lead).into(),
                role: req.role,
                name: req.name,
                lead: Some(req.lead),
                lifecycle: Lifecycle::Ephemeral,
                specialty: Some(req.specialty),
                model: Some("alt/small".into()),
                ..Default::default()
            };
            self.runtime
                .spawn_agent(AgentSetup {
                    agent: agent.clone(),
                    role: self.role.clone(),
                    toolbox: None,
                    mcp: None,
                    data: None,
                    engine: None,
                })
                .map_err(|e| e.to_string())?;
            Ok(agent)
        })
    }

    fn retire(&self, id: AgentId) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.runtime.remove_agent(&id).await.map_err(|e| e.to_string())?;
            self.retired.lock().unwrap().push(id);
            Ok(())
        })
    }
}

struct Org {
    runtime: Runtime,
    main: Arc<ScriptedModel>,
    host: Arc<FakeHost>,
    _dir: tempfile::TempDir,
}

fn spawn_call(id: &str, name: &str) -> ScriptedTurn {
    ScriptedTurn::ToolCalls(vec![ToolCall {
        id: id.into(),
        name: crate::sub_agents::NAME.into(),
        arguments: serde_json::json!({
            "name": name,
            "specialty": "只核对 CPI 口径",
            "task_title": format!("{name}：核对口径"),
            "task_description": "对照统计局口径，列出不一致的地方。"
        })
        .to_string(),
    }])
}

/// 组长 lead（岗位按 `role` 开不开临时小兵）。`with_host` 为假时不装建小兵的一方。
async fn org(role: Role, lead_script: Vec<ScriptedTurn>, with_host: bool) -> Org {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let main = Arc::new(ScriptedModel::new(lead_script));
    let alt = Arc::new(ScriptedModel::new([ScriptedTurn::Text("收到，开始核对".into())]));
    let mut models = ModelRegistry::new();
    models.insert("main", main.clone());
    models.insert("alt", alt);
    let config = RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    };
    let runtime = Runtime::new(store, models, config);
    runtime
        .spawn_agent(AgentSetup {
            agent: Agent {
                id: "lead".into(),
                role: "researcher".into(),
                name: "小宏".into(),
                ..Default::default()
            },
            role: role.clone(),
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    let host = Arc::new(FakeHost {
        runtime: runtime.clone(),
        role,
        spawned: Mutex::default(),
        retired: Mutex::default(),
    });
    if with_host {
        runtime.set_sub_agent_host(Some(host.clone()));
    }
    Org {
        runtime,
        main,
        host,
        _dir: dir,
    }
}

/// 等这几位员工各做完一轮（先后不论）。
async fn until_turns_end(rx: &mut broadcast::Receiver<RuntimeEvent>, agents: &[&str]) {
    let mut left: Vec<&str> = agents.to_vec();
    while !left.is_empty() {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等待事件超时")
            .unwrap();
        if let RuntimeEvent::TurnFinished { agent_id, .. } | RuntimeEvent::TurnFailed { agent_id, .. } = &e {
            left.retain(|a| *a != agent_id.as_str());
        }
    }
}

async fn until_turn_end_of(rx: &mut broadcast::Receiver<RuntimeEvent>, agent: &str) {
    until_turns_end(rx, &[agent]).await;
}

async fn tool_results(runtime: &Runtime, thread: &ThreadId) -> Vec<(bool, String)> {
    let stored = runtime.store().thread_messages(thread, None, 50).await.unwrap();
    stored
        .into_iter()
        .filter_map(|m| match m.body {
            Body::ToolResult { ok, output, .. } => Some((ok, output)),
            _ => None,
        })
        .collect()
}

fn tool_names(model: &ScriptedModel, i: usize) -> Vec<String> {
    model.requests()[i].tools.iter().map(|t| t.name.clone()).collect()
}

async fn wait_until(mut ok: impl FnMut() -> bool, what: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(tokio::time::Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn the_tool_is_off_unless_the_role_turns_it_on() {
    let o = org(role(false, None), vec![ScriptedTurn::Text("好的".into())], true).await;
    let mut rx = o.runtime.subscribe();
    o.runtime
        .send(&"lead".into(), ThreadId::new(), Author::human("张三"), "写周报")
        .await
        .unwrap();
    until_turn_end_of(&mut rx, "lead").await;
    assert!(!tool_names(&o.main, 0).contains(&"spawn_sub_agent".to_string()));
    o.runtime.shutdown().await;
}

#[tokio::test]
async fn lead_spawns_a_temporary_sub_agent_that_is_retired_when_the_task_closes() {
    let o = org(
        role(true, None),
        vec![spawn_call("c1", "CPI 核对兵"), ScriptedTurn::Text("派好了".into())],
        true,
    )
    .await;
    let mut rx = o.runtime.subscribe();
    let thread = ThreadId::new();
    o.runtime
        .send(&"lead".into(), thread.clone(), Author::human("张三"), "拆一下活")
        .await
        .unwrap();
    // 小兵接到任务就开工，和组长的这一轮同时跑。
    until_turns_end(&mut rx, &["lead", "lead-tmp-1"]).await;
    assert!(tool_names(&o.main, 0).contains(&"spawn_sub_agent".to_string()));
    let results = tool_results(&o.runtime, &thread).await;
    assert!(results[0].0 && results[0].1.contains("lead-tmp-1"), "{results:?}");
    // 真模型评测里组长派完会查进度、sleep 等着：工具说明和结果都叫他派完就结束这一轮。
    assert!(results[0].1.contains("派完手上没有别的事就结束这一轮"), "{results:?}");
    let spec = o.main.requests()[0]
        .tools
        .iter()
        .find(|t| t.name == "spawn_sub_agent")
        .map(|t| t.description.clone())
        .unwrap();
    assert!(
        spec.contains("结束这一轮") && spec.contains("不要用 list_tasks"),
        "{spec}"
    );

    // 建了一个临时小兵，同岗位、归组长管。
    let req = o.host.spawned.lock().unwrap()[0].clone();
    assert_eq!((req.lead.as_str(), req.role.as_str()), ("lead", "researcher"));
    assert_eq!(req.specialty, "只核对 CPI 口径");
    let sub = o
        .runtime
        .agents()
        .into_iter()
        .find(|a| a.id.as_str() == "lead-tmp-1")
        .unwrap();
    assert_eq!(sub.lifecycle, Lifecycle::Ephemeral);

    // 任务派给他，派活人是组长，结果写回组长的对话。
    let tasks = o.runtime.store().tasks(true, 10).await.unwrap();
    let task = tasks
        .iter()
        .find(|t| t.assignee == Some(sub.id.clone()))
        .unwrap()
        .clone();
    assert_eq!(task.title, "CPI 核对兵：核对口径");
    assert_eq!(task.origin_thread_id.as_ref(), Some(&thread));
    assert!(matches!(&task.created_by, Author::Agent { agent_id } if agent_id.as_str() == "lead"));

    // 受阻不收起，等人看。
    let blocked = TaskUpdate {
        status: Some(TaskStatus::Blocked),
        result: Some("缺 2025 年的权重".into()),
        ..Default::default()
    };
    o.runtime
        .update_task(
            &task.id,
            blocked,
            &Author::Agent {
                agent_id: sub.id.clone(),
            },
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(o.host.retired.lock().unwrap().is_empty(), "受阻的不收起");

    // 做完：等他闲下来收起，对话和任务留着。
    let done = TaskUpdate {
        status: Some(TaskStatus::Done),
        result: Some("口径一致".into()),
        ..Default::default()
    };
    o.runtime
        .update_task(&task.id, done, &Author::human("张三"))
        .await
        .unwrap();
    wait_until(|| !o.host.retired.lock().unwrap().is_empty(), "结项后没有收起临时小兵").await;
    assert_eq!(o.host.retired.lock().unwrap().as_slice(), std::slice::from_ref(&sub.id));
    assert!(o.runtime.agents().iter().all(|a| a.id != sub.id));
    assert!(o.runtime.store().task(&task.id).await.unwrap().is_some());
    o.runtime.shutdown().await;
}

#[tokio::test]
async fn lead_cannot_spawn_more_than_the_limit_or_without_a_host() {
    let o = org(
        role(true, Some(1)),
        vec![
            spawn_call("c1", "甲"),
            spawn_call("c2", "乙"),
            ScriptedTurn::Text("好".into()),
        ],
        true,
    )
    .await;
    let mut rx = o.runtime.subscribe();
    let thread = ThreadId::new();
    o.runtime
        .send(&"lead".into(), thread.clone(), Author::human("张三"), "拆活")
        .await
        .unwrap();
    until_turn_end_of(&mut rx, "lead").await;
    let results = tool_results(&o.runtime, &thread).await;
    assert!(results[0].0, "{results:?}");
    assert!(!results[1].0 && results[1].1.contains("上限 1 个"), "{results:?}");
    assert_eq!(o.host.spawned.lock().unwrap().len(), 1);
    o.runtime.shutdown().await;

    let o = org(
        role(true, None),
        vec![spawn_call("c1", "甲"), ScriptedTurn::Text("好".into())],
        false,
    )
    .await;
    let mut rx = o.runtime.subscribe();
    let thread = ThreadId::new();
    o.runtime
        .send(&"lead".into(), thread.clone(), Author::human("张三"), "拆活")
        .await
        .unwrap();
    until_turn_end_of(&mut rx, "lead").await;
    let results = tool_results(&o.runtime, &thread).await;
    assert!(!results[0].0 && results[0].1.contains("不能在线改组织"), "{results:?}");
    o.runtime.shutdown().await;
}
