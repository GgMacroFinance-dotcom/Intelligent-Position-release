//! 组长麾下的执行小兵（`docs/ip/m2-spec.md` D-50）：派活、同事名单、“最空闲的员工”和换模型。都用假模型。

use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, Author, ModelSlot, Role, ThreadId};
use ip_models::{ChatMessage, ModelRegistry, ScriptedModel, ScriptedTurn};
use tokio::sync::broadcast;

use crate::{AgentSetup, NewTask, Runtime, RuntimeConfig, RuntimeEvent, TaskUpdate};

fn role() -> Role {
    Role {
        id: "researcher".into(),
        name: Some("宏观研究员".into()),
        description: "撰写宏观经济研究报告。".into(),
        model: ModelSlot {
            default: "main/m".into(),
            escalate: None,
        },
        budget_per_day_usd: None,
        coordinator: false,
        approve_completion: false,
        report_plan: false,
        spawn_sub_agents: false,
        max_sub_agents: None,
        squad_name: None,
    }
}

fn agent(id: &str, lead: Option<&str>) -> Agent {
    Agent {
        id: id.into(),
        role: "researcher".into(),
        name: format!("员工{id}"),
        lead: lead.map(Into::into),
        specialty: lead.map(|_| "只核对数据口径".into()),
        model: lead.map(|_| "alt/small".into()),
        ..Default::default()
    }
}

fn texts(n: usize) -> Vec<ScriptedTurn> {
    (0..n).map(|i| ScriptedTurn::Text(format!("好的 {i}"))).collect()
}

struct Org {
    runtime: Runtime,
    main: Arc<ScriptedModel>,
    alt: Arc<ScriptedModel>,
    _dir: tempfile::TempDir,
}

/// 组长 lead、普通员工 w2、lead 麾下的小兵 a-sub（id 最小，看“最空闲的员工”会不会挑他）。
async fn org() -> Org {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let main = Arc::new(ScriptedModel::new(texts(8)));
    let alt = Arc::new(ScriptedModel::new(texts(8)));
    let mut models = ModelRegistry::new();
    models.insert("main", main.clone());
    models.insert("alt", alt.clone());
    let config = RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    };
    let runtime = Runtime::new(store, models, config);
    for a in [agent("lead", None), agent("w2", None), agent("a-sub", Some("lead"))] {
        runtime
            .spawn_agent(AgentSetup {
                agent: a,
                role: role(),
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    Org {
        runtime,
        main,
        alt,
        _dir: dir,
    }
}

fn by(id: &str) -> Author {
    Author::Agent { agent_id: id.into() }
}

fn task_for(assignee: &str) -> NewTask {
    NewTask {
        title: "核对 CPI 口径".into(),
        assignee: Some(assignee.into()),
        ..Default::default()
    }
}

async fn until_turn_end_of(rx: &mut broadcast::Receiver<RuntimeEvent>, agent: &str) {
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等待事件超时")
            .unwrap();
        if matches!(&e, RuntimeEvent::TurnFinished { agent_id, .. } | RuntimeEvent::TurnFailed { agent_id, .. } if agent_id.as_str() == agent)
        {
            return;
        }
    }
}

fn system_prompt(model: &ScriptedModel, i: usize) -> String {
    let ChatMessage::System { content } = &model.requests()[i].messages[0] else {
        panic!("首条应是系统提示词")
    };
    content.clone()
}

#[tokio::test]
async fn least_busy_skips_sub_agents() {
    let o = org().await;
    assert_eq!(o.runtime.least_busy(&"researcher".into()).unwrap().as_str(), "lead");
}

#[tokio::test]
async fn only_the_lead_and_humans_assign_to_a_sub_agent() {
    let o = org().await;
    let err = o.runtime.create_task(task_for("a-sub"), by("w2")).await.unwrap_err();
    assert!(err.to_string().contains("只有他的组长和人能给他派活"), "{err}");

    let mut rx = o.runtime.subscribe();
    o.runtime.create_task(task_for("a-sub"), by("lead")).await.unwrap();
    until_turn_end_of(&mut rx, "a-sub").await;
    o.runtime
        .create_task(task_for("a-sub"), Author::human("张三"))
        .await
        .unwrap();
    until_turn_end_of(&mut rx, "a-sub").await;

    // 别的员工也不能把任务转给小兵。
    let t = o
        .runtime
        .create_task(task_for("w2"), Author::human("张三"))
        .await
        .unwrap();
    until_turn_end_of(&mut rx, "w2").await;
    let update = TaskUpdate {
        assignee: Some("a-sub".into()),
        ..Default::default()
    };
    let err = o.runtime.update_task(&t.id, update, &by("w2")).await.unwrap_err();
    assert!(err.to_string().contains("只有他的组长和人能给他派活"), "{err}");
}

#[tokio::test]
async fn a_sub_agent_cannot_assign_work_to_employees() {
    let o = org().await;
    for to in ["w2", "lead"] {
        let err = o.runtime.create_task(task_for(to), by("a-sub")).await.unwrap_err();
        assert!(err.to_string().contains("不能把任务派给员工"), "{err}");
    }
    // 只写岗位、不写负责人的任务可以建（等人分派）。
    let t = NewTask {
        title: "要人补一份数据".into(),
        role: Some("researcher".into()),
        ..Default::default()
    };
    o.runtime.create_task(t, by("a-sub")).await.unwrap();
}

#[tokio::test]
async fn sub_agent_uses_its_own_model_and_sees_only_its_lead() {
    let o = org().await;
    let mut rx = o.runtime.subscribe();
    o.runtime
        .send(&"a-sub".into(), ThreadId::new(), Author::human("张三"), "看一下口径")
        .await
        .unwrap();
    until_turn_end_of(&mut rx, "a-sub").await;
    assert!(o.main.requests().is_empty(), "小兵不该调岗位的默认模型");
    assert_eq!(o.alt.requests()[0].model, "small");
    let prompt = system_prompt(&o.alt, 0);
    assert!(prompt.contains("组长 lead 麾下的执行小兵"), "{prompt}");
    assert!(prompt.contains("你的专项职责：只核对数据口径"), "{prompt}");
    assert!(prompt.contains("# 你的组长\n- 员工lead（id: lead）"), "{prompt}");
    assert!(!prompt.contains("# 同事"), "{prompt}");
}

#[tokio::test]
async fn lead_roster_lists_sub_agents_and_others_do_not_see_them() {
    let o = org().await;
    let mut rx = o.runtime.subscribe();
    for to in ["lead", "w2"] {
        o.runtime
            .send(&to.into(), ThreadId::new(), Author::human("张三"), "你好")
            .await
            .unwrap();
        until_turn_end_of(&mut rx, to).await;
    }
    let lead = system_prompt(&o.main, 0);
    assert!(
        lead.contains("# 同事\n可以用 create_task 把任务派给他们：\n- 员工w2"),
        "{lead}"
    );
    assert!(lead.contains("# 你麾下的小兵"), "{lead}");
    assert!(
        lead.contains("- 员工a-sub（id: a-sub，专项：只核对数据口径）"),
        "{lead}"
    );
    let w2 = system_prompt(&o.main, 1);
    assert!(w2.contains("员工lead（id: lead"), "{w2}");
    assert!(!w2.contains("a-sub") && !w2.contains("麾下"), "{w2}");
}
