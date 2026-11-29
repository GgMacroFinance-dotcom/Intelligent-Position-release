//! 模型端点满了时按重要度排队（D-47）：真的员工、真的一轮，模型是假的、同时只接一个请求。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, AgentId, Author, ModelSlot, Role, ThreadId};
use ip_models::{ChatMessage, ModelRegistry, ScriptedModel, ScriptedTurn};
use tokio::sync::broadcast;

use crate::{AgentSetup, QueueDisposition, ResourceContention, Runtime, RuntimeConfig, RuntimeEvent};

fn role(id: &str, coordinator: bool) -> Role {
    Role {
        id: id.into(),
        name: Some(if coordinator { "幕僚长" } else { "研究员" }.into()),
        description: "测试用的岗位。".into(),
        model: ModelSlot {
            default: "fake/m".into(),
            escalate: None,
        },
        budget_per_day_usd: None,
        coordinator,
        approve_completion: false,
        report_plan: false,
        spawn_sub_agents: false,
        max_sub_agents: None,
        squad_name: None,
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    runtime: Runtime,
    model: Arc<ScriptedModel>,
}

/// `hold` 给了的话，每次调模型流出第一片后要等测试放行：排队的测试靠它让第一位一直占着位置，
/// 不靠流得慢卡时间窗（CI 上数据库慢，原来约 180 毫秒的窗口有时来不及排齐四位）。
async fn fixture(hold: Option<Arc<tokio::sync::Semaphore>>) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    // 每次回复 6 片，每片 30 毫秒。
    let mut scripted = ScriptedModel::new([ScriptedTurn::Text("收到，这就去办，稍后回报结果。".into())])
        .with_delay(Duration::from_millis(30))
        .with_max_concurrency(1);
    if let Some(hold) = hold {
        scripted = scripted.with_hold(hold);
    }
    let model = Arc::new(scripted);
    let mut models = ModelRegistry::new();
    models.insert("fake", model.clone());
    let config = RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    };
    let runtime = Runtime::new(store, models, config);
    for (id, role_id, coordinator) in [
        ("sun", "chief", true),
        ("first", "research", false),
        ("a", "research", false),
        ("b", "research", false),
        ("c", "research", false),
    ] {
        runtime
            .spawn_agent(AgentSetup {
                agent: Agent {
                    id: id.into(),
                    role: role_id.into(),
                    name: format!("员工{id}"),
                    celestial_style: None,
                    ..Default::default()
                },
                role: role(role_id, coordinator),
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    Fixture {
        _dir: dir,
        runtime,
        model,
    }
}

async fn next(rx: &mut broadcast::Receiver<RuntimeEvent>) -> RuntimeEvent {
    tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("等待事件超时")
        .unwrap()
}

/// 收事件，顺带数做完了几轮、看没看到空队伍。
struct Watch {
    rx: broadcast::Receiver<RuntimeEvent>,
    finished: usize,
    cleared: bool,
}

impl Watch {
    async fn next(&mut self) -> RuntimeEvent {
        let e = next(&mut self.rx).await;
        match &e {
            RuntimeEvent::TurnFinished { .. } => self.finished += 1,
            RuntimeEvent::ResourceContention { contention } if contention.queue.is_empty() => self.cleared = true,
            _ => {}
        }
        e
    }

    /// 收事件直到看到满足条件的排队快照。
    async fn until_contention(&mut self, pred: impl Fn(&ResourceContention) -> bool) -> ResourceContention {
        loop {
            if let RuntimeEvent::ResourceContention { contention } = self.next().await
                && pred(&contention)
            {
                return contention;
            }
        }
    }
}

fn queued(c: &ResourceContention) -> Vec<&str> {
    c.queue
        .iter()
        .filter(|e| e.disposition == QueueDisposition::Queued)
        .map(|e| e.agent_id.as_str())
        .collect()
}

/// 每次请求是哪位员工发的：看系统提示词里的 id。
fn callers(model: &ScriptedModel) -> Vec<String> {
    model
        .requests()
        .iter()
        .map(|r| match &r.messages[0] {
            ChatMessage::System { content } => {
                let start = content.find("（id: ").expect("系统提示词里有 id") + "（id: ".len();
                content[start..].split('）').next().unwrap().to_string()
            }
            other => panic!("第一条不是系统提示词：{other:?}"),
        })
        .collect()
}

#[tokio::test]
async fn full_endpoint_serves_the_coordinator_then_bigger_planets_first() {
    let hold = Arc::new(tokio::sync::Semaphore::new(0));
    let f = fixture(Some(Arc::clone(&hold))).await;
    f.runtime
        .set_importance(HashMap::from([(AgentId::from("a"), 0.1), (AgentId::from("b"), 0.9)]));
    let mut w = Watch {
        rx: f.runtime.subscribe(),
        finished: 0,
        cleared: false,
    };
    let human = Author::human("张三");

    // first 先拿到唯一的位置，流出第一片后停着，等下面排齐了再放行。
    f.runtime
        .send(&"first".into(), ThreadId::new(), human.clone(), "写一份周报")
        .await
        .unwrap();
    loop {
        if let RuntimeEvent::Delta { agent_id, .. } = w.next().await
            && agent_id.as_str() == "first"
        {
            break;
        }
    }
    // 然后依次来了 a（10%）、c（没调过，50%）、b（90%）、sun（协调员）。
    let mut expect: Vec<&str> = Vec::new();
    for who in ["a", "c", "b", "sun"] {
        f.runtime
            .send(&who.into(), ThreadId::new(), human.clone(), "看一下")
            .await
            .unwrap();
        expect.push(who);
        let n = expect.len();
        w.until_contention(|c| queued(c).len() == n).await;
    }
    let c = f.runtime.contention();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].endpoint, "fake");
    assert_eq!(queued(&c[0]), ["sun", "b", "c", "a"]);
    assert_eq!(c[0].queue[0].agent_id.as_str(), "first");
    assert_eq!(c[0].queue[0].disposition, QueueDisposition::Prioritized);

    // 放行五次调用：都做完；排完时推一次空队伍。
    hold.add_permits(5);
    while w.finished < 5 {
        w.next().await;
    }
    assert!(w.cleared, "排完了要推一次空队伍");
    assert_eq!(callers(&f.model), ["first", "sun", "b", "c", "a"]);
    assert!(f.runtime.contention().is_empty());
}

#[tokio::test]
async fn coordinator_roster_shows_manual_importance_rounded_to_tens() {
    let f = fixture(None).await;
    f.runtime
        .set_importance(HashMap::from([(AgentId::from("a"), 0.73), (AgentId::from("b"), 0.0)]));
    let mut rx = f.runtime.subscribe();
    let human = Author::human("张三");
    for who in ["sun", "first"] {
        f.runtime
            .send(&who.into(), ThreadId::new(), human.clone(), "安排一下")
            .await
            .unwrap();
        loop {
            if let RuntimeEvent::TurnFinished { agent_id, .. } = next(&mut rx).await
                && agent_id.as_str() == who
            {
                break;
            }
        }
    }
    let requests = f.model.requests();
    let system = |i: usize| match &requests[i].messages[0] {
        ChatMessage::System { content } => content.clone(),
        other => panic!("{other:?}"),
    };
    let sun = system(0);
    assert!(sun.contains("员工a（id: a，岗位：研究员，重要度 70%）"), "{sun}");
    assert!(sun.contains("员工b（id: b，岗位：研究员，重要度 0%）"), "{sun}");
    assert!(sun.contains("员工c（id: c，岗位：研究员）"), "没调过的不写：{sun}");
    assert!(sun.contains("没写的按 50%"), "{sun}");
    let first = system(1);
    assert!(!first.contains("重要度"), "不是协调员的看不到重要度：{first}");
}
