//! 按重要度倾斜预算（`docs/ip/m2-spec.md` D-55，桌面外壳后端适配清单第 4 项第二步）：
//! 岗位预算紧张时只有协调员和重要度高的员工保留升级模型；用满时推 `role_budget_cap` 的反馈，预算又够用时清掉。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, AgentId, Author, ModelSlot, Role, ThreadId};
use ip_models::{ModelRegistry, Price, ScriptedModel, ScriptedTurn, Usage};
use tokio::sync::broadcast;

use crate::{
    AgentSetup, ContentionKind, QueueDisposition, ResourceContention, Runtime, RuntimeConfig, RuntimeEvent, budget,
};

/// 默认模型 fake/m，升级模型 fake/big；每日预算 $0.00095，紧张线是它的 80%（$0.00076）。
fn role(budget: Option<f64>) -> Role {
    Role {
        id: "researcher".into(),
        name: Some("研究员".into()),
        description: "测试岗位".into(),
        model: ModelSlot {
            default: "fake/m".into(),
            escalate: Some("fake/big".into()),
        },
        budget_per_day_usd: budget,
        coordinator: false,
        approve_completion: false,
        report_plan: false,
        spawn_sub_agents: false,
        max_sub_agents: None,
        squad_name: None,
    }
}

fn agent(id: &str) -> Agent {
    Agent {
        id: id.into(),
        role: "researcher".into(),
        name: format!("员工{id}"),
        ..Default::default()
    }
}

const LIMIT: f64 = 0.000_95;

/// 两位员工：hi 重要度 90%，lo 没调过（按 50%）。每次调模型 100 个 token、两个模型都是每百万 1 美元，
/// 也就是每一轮 $0.0001。
async fn fixture() -> (tempfile::TempDir, Runtime, Arc<ScriptedModel>) {
    let dir = tempfile::tempdir().unwrap();
    let model = Arc::new(ScriptedModel::new([ScriptedTurn::Text("好".into())]).with_usage(Usage {
        prompt_tokens: 100,
        completion_tokens: 0,
        cached_tokens: 0,
        cache_write_tokens: 0,
    }));
    let mut models = ModelRegistry::new();
    models.insert("fake", model.clone());
    for name in ["fake/m", "fake/big"] {
        models.set_price(
            name,
            Price {
                input: 1.0,
                cached_input: None,
                output: 1.0,
                cache_write: None,
            },
        );
    }
    let config = RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    };
    let rt = Runtime::new(
        ip_store::testing::store_at(dir.path().join("ip.db")).await,
        models,
        config,
    );
    for id in ["hi", "lo"] {
        rt.spawn_agent(AgentSetup {
            agent: agent(id),
            role: role(Some(LIMIT)),
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    }
    rt.set_importance(HashMap::from([(AgentId::from("hi"), 0.9)]));
    (dir, rt, model)
}

/// 让这位员工做一轮要升级的工作，回这一轮是不是做完了。
async fn escalated_turn(rt: &Runtime, rx: &mut broadcast::Receiver<RuntimeEvent>, id: &str) -> bool {
    rt.send_with(&id.into(), ThreadId::new(), Author::human("张三"), "难题", true)
        .await
        .unwrap();
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等这一轮结束")
            .unwrap();
        match e {
            RuntimeEvent::TurnFinished { .. } => return true,
            RuntimeEvent::TurnFailed { .. } => return false,
            _ => {}
        }
    }
}

fn last_model(model: &ScriptedModel) -> String {
    model.requests().last().unwrap().model.clone()
}

/// 已经推出来的“退回默认模型”提示（D-62）。
fn downgrade_events(rx: &mut broadcast::Receiver<RuntimeEvent>) -> Vec<ResourceContention> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let RuntimeEvent::ResourceContention { contention } = e
            && contention.kind == ContentionKind::BudgetDowngrade
        {
            out.push(contention);
        }
    }
    out
}

async fn until_budget_event(rx: &mut broadcast::Receiver<RuntimeEvent>) -> ResourceContention {
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等预算用满的反馈")
            .unwrap();
        if let RuntimeEvent::ResourceContention { contention } = e
            && contention.kind == ContentionKind::RoleBudgetCap
        {
            return contention;
        }
    }
}

#[test]
fn tight_line_and_who_keeps_the_escalated_model() {
    assert!(!budget::is_tight(0.79, 1.0));
    assert!(budget::is_tight(0.8, 1.0));
    assert!(!budget::is_tight(5.0, 0.0), "没设预算不算紧张");
    assert!(budget::keeps_escalate(true, 0.0), "协调员总是保留");
    assert!(budget::keeps_escalate(false, 0.7));
    assert!(budget::keeps_escalate(false, 0.699_999_999_9), "滑块给的 70% 也算");
    assert!(!budget::keeps_escalate(false, 0.5), "没调过的按 50%，退回默认模型");
}

#[tokio::test]
async fn tight_budget_keeps_the_escalated_model_for_important_agents_only() {
    let (_dir, rt, model) = fixture().await;
    let mut rx = rt.subscribe();
    // 前 8 轮还不紧张（开始时最多用了 $0.0007）：都用升级模型。
    for _ in 0..8 {
        assert!(escalated_turn(&rt, &mut rx, "lo").await);
        assert_eq!(last_model(&model), "big");
    }
    // 第 9 轮开始时用了 $0.0008，过了紧张线：没调过重要度的 lo 退回默认模型。
    let mut events = rt.subscribe();
    assert!(escalated_turn(&rt, &mut rx, "lo").await);
    assert_eq!(last_model(&model), "m", "lo 退回默认模型");
    // 退回默认模型时推一条提示（D-62），这一轮结束清掉。
    let notes = downgrade_events(&mut events);
    assert_eq!(notes.len(), 2, "列上一次、清掉一次");
    let shown = &notes[0];
    assert_eq!(shown.endpoint, "researcher");
    assert_eq!(shown.queue.len(), 1);
    assert_eq!(shown.queue[0].agent_id.as_str(), "lo");
    assert_eq!(shown.queue[0].disposition, QueueDisposition::Downgraded);
    assert!(
        shown.queue[0].reason.contains("重要度 50% 不到 70%"),
        "{}",
        shown.queue[0].reason
    );
    assert!(
        shown.summary.contains("研究员") && shown.summary.contains("用默认模型"),
        "{}",
        shown.summary
    );
    assert_eq!(shown.budget.as_ref().unwrap().limit_usd, LIMIT);
    let json = serde_json::to_value(shown).unwrap();
    assert_eq!(json["kind"], "budget_downgrade");
    assert_eq!(json["queue"][0]["disposition"], "downgraded");
    assert!(notes[1].queue.is_empty(), "这一轮结束清掉");
    // hi 重要度 90%：还用升级模型，不推提示。
    assert!(escalated_turn(&rt, &mut rx, "hi").await);
    assert_eq!(last_model(&model), "big", "hi 保留升级模型");
    assert!(downgrade_events(&mut events).is_empty());
    // 用了 $0.0010，刚过上限，还没有哪一轮被拒：不推用满的反馈。
    assert!(rt.contention().is_empty(), "还没有人被拒");
}

#[tokio::test]
async fn a_used_up_budget_is_reported_and_cleared_when_the_budget_is_raised() {
    let (_dir, rt, model) = fixture().await;
    let mut rx = rt.subscribe();
    for _ in 0..10 {
        assert!(escalated_turn(&rt, &mut rx, "lo").await);
    }
    let calls = model.requests().len();
    // 用了 $0.0010，超过上限 $0.00095：这一轮不调模型，推岗位预算用满的反馈。
    let mut events = rt.subscribe();
    assert!(!escalated_turn(&rt, &mut rx, "hi").await, "预算用满，这一轮失败");
    assert_eq!(model.requests().len(), calls, "没再调模型");
    let capped = until_budget_event(&mut events).await;
    assert_eq!(capped.endpoint, "researcher");
    assert_eq!(capped.capacity, 0);
    let ids: Vec<&str> = capped.queue.iter().map(|e| e.agent_id.as_str()).collect();
    assert_eq!(ids, ["hi", "lo"], "这个岗位的员工都停着，重要度高的在前");
    assert!(capped.queue.iter().all(|e| e.disposition == QueueDisposition::Paused));
    assert_eq!(capped.queue[0].rank, 1);
    assert!(
        capped.summary.contains("研究员") && capped.summary.contains("UTC 0 点后恢复"),
        "{}",
        capped.summary
    );
    let budget = capped.budget.as_ref().unwrap();
    assert_eq!(budget.limit_usd, LIMIT);
    assert!(budget.spent_usd >= LIMIT);
    let json = serde_json::to_value(&capped).unwrap();
    assert_eq!(json["kind"], "role_budget_cap");
    assert_eq!(json["queue"][0]["disposition"], "paused");
    assert_eq!(rt.contention(), vec![capped.clone()], "连上的设备也拉得到");

    // 再来一位也被拒：反馈只推一次。
    assert!(!escalated_turn(&rt, &mut rx, "lo").await);
    // 人调了重要度：按新的先后再推一次。
    rt.set_importance(HashMap::from([(AgentId::from("lo"), 1.0)]));
    let again = until_budget_event(&mut events).await;
    assert_eq!(again.queue[0].agent_id.as_str(), "lo");
    assert_eq!(again.occurred_at_ms, capped.occurred_at_ms, "还是同一次用满");

    // 在线调高了预算（服务端改岗位时调 add_role）：推空的队伍清掉。
    rt.add_role(role(Some(1.0)));
    let cleared = until_budget_event(&mut events).await;
    assert_eq!(cleared.endpoint, "researcher");
    assert!(cleared.queue.is_empty() && cleared.budget.is_none());
    assert!(rt.contention().is_empty());
}

#[tokio::test]
async fn a_cap_from_yesterday_is_cleared_on_recheck() {
    let (_dir, rt, _model) = fixture().await;
    let mut events = rt.subscribe();
    crate::budget_cap::capped_on(&rt.shared, &role(Some(LIMIT)), 0.001, LIMIT, 0);
    assert_eq!(until_budget_event(&mut events).await.queue.len(), 2);
    // 记的是 1970-01-01 那天：今天再查时清掉。
    rt.shared.recheck_budget_caps().await;
    assert!(until_budget_event(&mut events).await.queue.is_empty());
    assert!(rt.contention().is_empty());
}
