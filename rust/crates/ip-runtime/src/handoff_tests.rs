//! 换执行方时的交接摘要（`docs/ip/m2-spec.md` D-66）：换了引擎，或两轮引擎之间有内置循环做过事，
//! 引擎拿到员工之前的回复、计划、改过的文件和测试结果；同一个引擎续接自己的会话时不重复交。
//! 引擎是假的，只记下每一轮的输入。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ip_core::{Agent, Author, Body, Message, MessageId, ModelSlot, PlanStep, PlanStepStatus, Role, ThreadId, now_ms};
use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn};
use ip_store::{EngineSession, SessionUsage};
use ip_tools::{Limits, Sandbox, Toolbox};
use serde_json::json;

use crate::engine::{BoxFuture, Engine, TurnContext, TurnReport};
use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};

fn role() -> Role {
    Role {
        id: "r".into(),
        name: None,
        description: "测试岗位".into(),
        model: ModelSlot {
            default: "fake/m".into(),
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

#[derive(Default)]
struct RecordingEngine {
    inputs: Mutex<Vec<String>>,
}

impl Engine for RecordingEngine {
    fn kind(&self) -> &str {
        "new"
    }

    fn turn_timeout(&self) -> Duration {
        Duration::from_secs(10)
    }

    fn turn<'a>(&'a self, ctx: TurnContext<'a>) -> BoxFuture<'a, TurnReport> {
        Box::pin(async move {
            self.inputs.lock().unwrap().push(ctx.input.to_string());
            let _ = ctx.sink.append(Body::text("收到，接着做")).await;
            TurnReport {
                steps: 1,
                session_id: Some("s-new".into()),
                ..TurnReport::default()
            }
        })
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    _workspace: tempfile::TempDir,
    rt: Runtime,
    engine: Arc<RecordingEngine>,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let mut models = ModelRegistry::new();
    models.insert("fake", Arc::new(ScriptedModel::new([ScriptedTurn::Text("好".into())])));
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
    let engine = Arc::new(RecordingEngine::default());
    rt.spawn_agent(AgentSetup {
        agent: Agent {
            id: "e".into(),
            role: "r".into(),
            name: "员工e".into(),
            ..Default::default()
        },
        role: role(),
        toolbox: Some(Toolbox::new(workspace.path(), Sandbox::None, Limits::default()).unwrap()),
        mcp: None,
        data: None,
        engine: Some(engine.clone() as Arc<dyn Engine>),
    })
    .unwrap();
    Fixture {
        _dir: dir,
        _workspace: workspace,
        rt,
        engine,
    }
}

fn at(thread: &ThreadId, at_ms: i64, author: Author, body: Body) -> Message {
    Message {
        id: MessageId::new(),
        thread_id: thread.clone(),
        at_ms,
        author,
        body,
        notice: None,
    }
}

fn me() -> Author {
    Author::Agent { agent_id: "e".into() }
}

/// 存一段之前的工作：人的请求（`t0`）、员工的回复、改文件、跑测试（`t1` 起），再存一份计划。回人的那条消息。
async fn earlier_work(f: &Fixture, thread: &ThreadId, t0: i64, t1: i64) -> Message {
    let store = f.rt.store();
    let ask = at(thread, t0, Author::human("张三"), Body::text("把增长率脚本修好"));
    let messages = [
        ask.clone(),
        at(thread, t1, me(), Body::text("我先看看脚本，再跑一遍测试")),
        at(
            thread,
            t1 + 1,
            me(),
            Body::ToolCall {
                call_id: "c1".into(),
                name: "edit_file".into(),
                input: json!({"path": "growth.sh", "old_string": "a", "new_string": "b"}),
            },
        ),
        at(
            thread,
            t1 + 2,
            me(),
            Body::ToolResult {
                call_id: "c1".into(),
                ok: true,
                output: "已改".into(),
            },
        ),
        at(
            thread,
            t1 + 3,
            me(),
            Body::ToolCall {
                call_id: "c2".into(),
                name: "shell".into(),
                input: json!({"command": "bash test_growth.sh"}),
            },
        ),
        at(
            thread,
            t1 + 4,
            me(),
            Body::ToolResult {
                call_id: "c2".into(),
                ok: false,
                output: "断言失败：期望 5.2".into(),
            },
        ),
    ];
    for m in messages {
        store.append_message(m).await.unwrap();
    }
    store
        .put_plan(
            thread.clone(),
            "e".into(),
            vec![
                PlanStep {
                    step: "改脚本".into(),
                    status: PlanStepStatus::Completed,
                    needs_human: false,
                },
                PlanStep {
                    step: "让测试通过".into(),
                    status: PlanStepStatus::InProgress,
                    needs_human: false,
                },
            ],
            None,
            t1,
        )
        .await
        .unwrap();
    ask
}

async fn session(f: &Fixture, thread: &ThreadId, engine: &str, last: &Message, updated_at_ms: i64) {
    f.rt.store()
        .put_engine_session(EngineSession {
            agent_id: "e".into(),
            thread_id: thread.clone(),
            engine: engine.into(),
            session_id: "s-old".into(),
            last_message: last.id.clone(),
            updated_at_ms,
            used: SessionUsage::default(),
        })
        .await
        .unwrap();
}

async fn ask(f: &Fixture, thread: &ThreadId, text: &str) -> String {
    let mut rx = f.rt.subscribe();
    f.rt.send(&"e".into(), thread.clone(), Author::human("张三"), text)
        .await
        .unwrap();
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等这一轮结束")
            .unwrap();
        if matches!(e, RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. }) {
            break;
        }
    }
    f.engine.inputs.lock().unwrap().last().cloned().expect("引擎跑过一轮")
}

fn assert_handed_over(input: &str) {
    assert!(input.contains("【交接】"), "{input}");
    assert!(input.contains("我先看看脚本，再跑一遍测试"), "员工之前的回复：{input}");
    assert!(input.contains("- [x] 改脚本\n- [>] 让测试通过"), "计划：{input}");
    assert!(
        input.contains("改过的文件（按最后一次改的先后）：\n- growth.sh"),
        "{input}"
    );
    assert!(input.contains("- 失败：bash test_growth.sh"), "{input}");
    assert!(input.contains("断言失败：期望 5.2"), "{input}");
    assert!(input.contains("接着查"), "人的新消息照样在：{input}");
    // 交接摘要在对话记录前面，员工之前的回复在人的新消息前面。
    let handoff = input.find("【交接】").unwrap();
    let reply = input.find("我先看看脚本").unwrap();
    let latest = input.find("接着查").unwrap();
    assert!(handoff < reply && reply < latest, "{input}");
}

#[tokio::test]
async fn switching_engines_hands_over_the_earlier_work() {
    let f = fixture().await;
    let thread = ThreadId::new();
    let now = now_ms();
    let last = earlier_work(&f, &thread, now - 10_000, now - 9_000).await;
    // 上一个引擎是别的种类：会话不续接，新引擎开新会话。
    session(&f, &thread, "old", &last, now - 5_000).await;
    let input = ask(&f, &thread, "接着查").await;
    assert_handed_over(&input);
}

#[tokio::test]
async fn work_done_by_the_builtin_loop_between_engine_turns_is_handed_over() {
    let f = fixture().await;
    let thread = ThreadId::new();
    let now = now_ms();
    // 引擎上一轮在 now - 9_500 保存了会话，之后内置循环替员工做了事。
    let last = earlier_work(&f, &thread, now - 10_000, now - 9_000).await;
    session(&f, &thread, "new", &last, now - 9_500).await;
    let input = ask(&f, &thread, "接着查").await;
    assert_handed_over(&input);
}

#[tokio::test]
async fn resuming_its_own_session_hands_nothing_over() {
    let f = fixture().await;
    let thread = ThreadId::new();
    let now = now_ms();
    // 员工的消息都是引擎自己上一轮写的（早于会话的保存时刻），它的会话里有。
    let last = earlier_work(&f, &thread, now - 10_000, now - 9_000).await;
    session(&f, &thread, "new", &last, now - 5_000).await;
    let input = ask(&f, &thread, "接着查").await;
    assert!(!input.contains("【交接】"), "{input}");
    assert!(!input.contains("我先看看脚本"), "{input}");
    assert!(input.contains("接着查"), "{input}");
}

#[tokio::test]
async fn first_turn_without_earlier_work_hands_nothing_over() {
    let f = fixture().await;
    let thread = ThreadId::new();
    let input = ask(&f, &thread, "接着查").await;
    assert!(!input.contains("【交接】"), "{input}");
    // 第二轮续接自己的会话，也不交。
    let input = ask(&f, &thread, "再看看").await;
    assert!(!input.contains("【交接】"), "{input}");
    assert!(!input.contains("收到，接着做"), "引擎自己的回复不重复交：{input}");
}
