use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, AgentId, Author, Body, ModelSlot, Notice, Role, RoleId, ThreadId};
use ip_models::{ChatMessage, ModelRegistry, ScriptedModel, ScriptedTurn, ToolCall};
use ip_tools::{Limits, Sandbox, Toolbox};
use tokio::sync::broadcast;

use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeError, RuntimeEvent, prompt};

struct Fixture {
    _dir: tempfile::TempDir,
    runtime: Runtime,
    model: Arc<ScriptedModel>,
    workspace: tempfile::TempDir,
}

fn role(model: &str) -> Role {
    Role {
        id: "researcher".into(),
        name: Some("宏观研究员".into()),
        description: "撰写宏观经济研究报告。".into(),
        model: ModelSlot {
            default: model.into(),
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

fn agent(id: &str) -> Agent {
    Agent {
        id: id.into(),
        role: "researcher".into(),
        name: format!("员工{id}"),
        celestial_style: None,
        ..Default::default()
    }
}

/// 关掉岗位记忆的配置（记忆默认开）。
fn memory_off() -> RuntimeConfig {
    RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    }
}

async fn fixture(turns: Vec<ScriptedTurn>, config: RuntimeConfig) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let model = Arc::new(ScriptedModel::new(turns));
    let mut models = ModelRegistry::new();
    models.insert("fake", model.clone());
    Fixture {
        _dir: dir,
        runtime: Runtime::new(store, models, config),
        model,
        workspace: tempfile::tempdir().unwrap(),
    }
}

impl Fixture {
    fn spawn(&self, id: &str, with_tools: bool) {
        let toolbox = with_tools.then(|| {
            Toolbox::new(self.workspace.path(), Sandbox::None, Limits::default())
                .unwrap()
                .allow_unisolated_shell()
        });
        self.runtime
            .spawn_agent(AgentSetup {
                agent: agent(id),
                role: role("fake/m"),
                toolbox,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
}

fn human() -> Author {
    Author::human("张三")
}

/// 等一轮里的下一个事件最多等多久。只用来防卡死，所以给得宽：Windows 上员工第一次执行命令要冷启动 PowerShell，
/// CI 机器上平时约 5 秒，见过三十几秒的。
pub(crate) const TURN_WAIT: Duration = Duration::from_secs(120);

/// 收事件直到某个员工的一轮结束，返回收到的全部事件。
async fn until_agent_turn_end(rx: &mut broadcast::Receiver<RuntimeEvent>, agent: &str) -> Vec<RuntimeEvent> {
    let mut seen = Vec::new();
    loop {
        let e = tokio::time::timeout(TURN_WAIT, rx.recv())
            .await
            .expect("等待事件超时")
            .unwrap();
        let end = matches!(&e, RuntimeEvent::TurnFinished { agent_id, .. } | RuntimeEvent::TurnFailed { agent_id, .. } if agent_id.as_str() == agent);
        seen.push(e);
        if end {
            return seen;
        }
    }
}

/// 收事件直到这一轮结束，返回收到的全部事件。
async fn until_turn_end(rx: &mut broadcast::Receiver<RuntimeEvent>) -> Vec<RuntimeEvent> {
    let mut seen = Vec::new();
    loop {
        let e = tokio::time::timeout(TURN_WAIT, rx.recv())
            .await
            .expect("等待事件超时")
            .unwrap();
        let end = matches!(e, RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. });
        seen.push(e);
        if end {
            return seen;
        }
    }
}

#[tokio::test]
async fn text_reply_is_streamed_and_stored() {
    let config = RuntimeConfig {
        org_prompt: "公司规则：结论先行。".into(),
        ..RuntimeConfig::default()
    };
    let f = fixture(vec![ScriptedTurn::Text("收到，开始写研报".into())], config).await;
    f.spawn("a1", false);
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), "写一份 CPI 点评")
        .await
        .unwrap();

    let events = until_turn_end(&mut rx).await;
    let deltas: String = events
        .iter()
        .filter_map(|e| match e {
            RuntimeEvent::Delta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, "收到，开始写研报");
    assert!(matches!(
        events.last(),
        Some(RuntimeEvent::TurnFinished { steps: 1, .. })
    ));

    let stored = f.runtime.store().thread_messages(&thread, None, 10).await.unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[1].body, Body::text("收到，开始写研报"));

    let req = &f.model.requests()[0];
    assert_eq!(req.model, "m");
    let names: Vec<&str> = req.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "create_task",
            "update_task",
            "list_tasks",
            "ask_human",
            "memory_search",
            "memory_read",
            "memory_note"
        ],
        "没有工作目录也有组织工具和记忆工具（记忆默认开）"
    );
    let ChatMessage::System { content } = &req.messages[0] else {
        panic!("首条应是系统提示词")
    };
    assert!(
        content.starts_with("公司规则：结论先行。\n\n# 岗位：宏观研究员\n撰写宏观经济研究报告。"),
        "{content}"
    );
    // 系统提示词只说明消息上标了时间，本身不带日期，每天都一样；日期标在下面的用户消息上。
    assert!(content.contains("发送时间和时区"), "{content}");
    assert_eq!(
        req.messages[1],
        ChatMessage::user(format!("[{}] 写一份 CPI 点评", prompt::sent_at(stored[0].at_ms, 0)))
    );
}

#[test]
fn sent_at_is_utc_date_weekday_and_minute() {
    assert_eq!(prompt::sent_at(0, 0), "1970-01-01 周四 00:00 UTC");
    assert_eq!(prompt::sent_at(1_794_662_556_726, 0), "2026-11-14 周六 13:22 UTC");
    assert_eq!(prompt::sent_at(951_782_400_000, 0), "2000-02-29 周二 00:00 UTC");
    assert_eq!(prompt::sent_at(951_868_799_999, 0), "2000-02-29 周二 23:59 UTC");
    // 按配置的时区换成当地时间，日期和星期跟着走。
    let t = 1_794_662_556_726;
    assert_eq!(prompt::sent_at(t, 480), "2026-11-14 周六 21:22 UTC+08:00");
    assert_eq!(prompt::sent_at(t, 660), "2026-11-15 周日 00:22 UTC+11:00");
    assert_eq!(prompt::sent_at(t, -330), "2026-11-14 周六 07:52 UTC-05:30");
    assert_eq!(prompt::sent_at(0, -300), "1969-12-31 周三 19:00 UTC-05:00");
}

#[tokio::test]
async fn tool_calls_are_executed_and_fed_back() {
    let call = ToolCall {
        id: "c1".into(),
        name: "shell".into(),
        // `;` 在 sh 和 PowerShell 里都行，Windows PowerShell 5.1 没有 `&&`。
        arguments: r#"{"command":"echo 数据已下载 > data.txt; cat data.txt"}"#.into(),
    };
    let f = fixture(
        vec![
            ScriptedTurn::ToolCalls(vec![call.clone()]),
            ScriptedTurn::Text("完成".into()),
        ],
        RuntimeConfig::default(),
    )
    .await;
    f.spawn("a1", true);
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), "下载数据")
        .await
        .unwrap();
    let events = until_turn_end(&mut rx).await;
    assert!(
        matches!(events.last(), Some(RuntimeEvent::TurnFinished { steps: 2, .. })),
        "{events:?}"
    );
    assert!(f.workspace.path().join("data.txt").exists());

    let stored = f.runtime.store().thread_messages(&thread, None, 10).await.unwrap();
    let kinds: Vec<&str> = stored
        .iter()
        .map(|m| match &m.body {
            Body::Text { .. } => "text",
            Body::ToolCall { .. } => "call",
            Body::ToolResult { .. } => "result",
            Body::Summary { .. } => "summary",
        })
        .collect();
    assert_eq!(kinds, ["text", "call", "result", "text"]);

    let reqs = f.model.requests();
    assert_eq!(reqs[0].tools.len(), 12);
    let second = &reqs[1].messages;
    assert_eq!(
        second[2],
        ChatMessage::Assistant {
            content: None,
            tool_calls: vec![call]
        }
    );
    let ChatMessage::Tool { tool_call_id, content } = &second[3] else {
        panic!("{second:?}")
    };
    assert_eq!(tool_call_id, "c1");
    assert!(content.replace("\r\n", "\n").starts_with("数据已下载\n"), "{content}");
}

#[tokio::test]
async fn step_limit_stops_runaway_loops() {
    let call = ToolCall {
        id: "c".into(),
        name: "list_dir".into(),
        arguments: "{}".into(),
    };
    let config = RuntimeConfig {
        max_steps: 3,
        ..RuntimeConfig::default()
    };
    let f = fixture(vec![ScriptedTurn::ToolCalls(vec![call])], config).await;
    f.spawn("a1", true);
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), "随便看看")
        .await
        .unwrap();
    let events = until_turn_end(&mut rx).await;
    let Some(RuntimeEvent::TurnFailed { error, .. }) = events.last() else {
        panic!("{events:?}")
    };
    assert!(error.contains("3 步"), "{error}");
    assert_eq!(f.model.requests().len(), 3);
    let stored = f.runtime.store().thread_messages(&thread, None, 20).await.unwrap();
    assert_eq!(stored.last().unwrap().author, Author::System);
}

#[tokio::test]
async fn unknown_endpoint_fails_the_turn_not_the_agent() {
    let f = fixture(vec![ScriptedTurn::Text("ok".into())], RuntimeConfig::default()).await;
    f.runtime
        .spawn_agent(AgentSetup {
            agent: agent("a1"),
            role: role("nowhere/m"),
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    let mut rx = f.runtime.subscribe();
    for _ in 0..2 {
        f.runtime
            .send(&"a1".into(), ThreadId::new(), human(), "在吗")
            .await
            .unwrap();
        let events = until_turn_end(&mut rx).await;
        assert!(matches!(events.last(), Some(RuntimeEvent::TurnFailed { .. })));
    }
}

#[tokio::test]
async fn spawn_and_send_errors() {
    let f = fixture(vec![ScriptedTurn::Text("ok".into())], RuntimeConfig::default()).await;
    f.spawn("a1", false);
    let dup = f.runtime.spawn_agent(AgentSetup {
        agent: agent("a1"),
        role: role("fake/m"),
        toolbox: None,
        mcp: None,
        data: None,
        engine: None,
    });
    assert!(matches!(dup, Err(RuntimeError::DuplicateAgent(_))));
    let mut wrong = agent("a2");
    wrong.role = "ops".into();
    let mismatch = f.runtime.spawn_agent(AgentSetup {
        agent: wrong,
        role: role("fake/m"),
        toolbox: None,
        mcp: None,
        data: None,
        engine: None,
    });
    assert!(matches!(mismatch, Err(RuntimeError::RoleMismatch(..))));
    let missing = f.runtime.send(&"nobody".into(), ThreadId::new(), human(), "hi").await;
    assert!(matches!(missing, Err(RuntimeError::UnknownAgent(_))));
    assert_eq!(f.runtime.agents().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_agents_work_concurrently() {
    let f = fixture(vec![ScriptedTurn::Text("好的".into())], RuntimeConfig::default()).await;
    let n = 200;
    for i in 0..n {
        f.spawn(&format!("a{i}"), false);
    }
    let mut rx = f.runtime.subscribe();
    for i in 0..n {
        f.runtime
            .send(&format!("a{i}").into(), ThreadId::new(), human(), "开始")
            .await
            .unwrap();
    }
    let mut finished = 0;
    while finished < n {
        match tokio::time::timeout(Duration::from_secs(20), rx.recv()).await.unwrap() {
            Ok(RuntimeEvent::TurnFinished { .. }) => finished += 1,
            Ok(RuntimeEvent::TurnFailed { error, .. }) => panic!("{error}"),
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(e) => panic!("{e}"),
        }
    }
    f.runtime.shutdown().await;
    assert!(f.runtime.agents().is_empty());
}

#[test]
fn history_keeps_only_own_tool_traffic_and_repairs_gaps() {
    let me = agent("me");
    let t = ThreadId::new();
    let other: Author = Author::Agent {
        agent_id: "other".into(),
    };
    let mine: Author = Author::Agent { agent_id: "me".into() };
    let msg = |author: &Author, body: Body| ip_core::Message {
        id: ip_core::MessageId::new(),
        thread_id: t.clone(),
        at_ms: 0,
        author: author.clone(),
        body,
        notice: None,
    };
    let history = vec![
        msg(
            &mine,
            Body::ToolResult {
                call_id: "old".into(),
                ok: true,
                output: "截断前的结果".into(),
            },
        ),
        msg(&other, Body::text("数据我已经整理好")),
        msg(
            &other,
            Body::ToolCall {
                call_id: "x".into(),
                name: "shell".into(),
                input: serde_json::json!({}),
            },
        ),
        msg(&mine, Body::text("我先看一下")),
        msg(
            &mine,
            Body::ToolCall {
                call_id: "c1".into(),
                name: "shell".into(),
                input: "坏 json".into(),
            },
        ),
        msg(&Author::System, Body::text("重启")),
    ];
    let out = prompt::history(&me, &history, 0);
    assert_eq!(
        out,
        vec![
            ChatMessage::user("[1970-01-01 周四 00:00 UTC] [同事 other] 数据我已经整理好"),
            ChatMessage::Assistant {
                content: Some("我先看一下".into()),
                tool_calls: vec![ToolCall {
                    id: "c1".into(),
                    name: "shell".into(),
                    arguments: "坏 json".into()
                }],
            },
            ChatMessage::Tool {
                tool_call_id: "c1".into(),
                content: "[失败] 工具没有返回结果".into()
            },
            ChatMessage::user("[1970-01-01 周四 00:00 UTC] [系统] 重启"),
        ]
    );
}

#[tokio::test]
async fn escalate_uses_bigger_model_and_least_busy_balances() {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let small =
        Arc::new(ScriptedModel::new([ScriptedTurn::Text("小模型".into())]).with_delay(Duration::from_millis(20)));
    let big = Arc::new(ScriptedModel::new([ScriptedTurn::Text("大模型".into())]));
    let mut models = ModelRegistry::new();
    models.insert("small", small.clone());
    models.insert("big", big.clone());
    let runtime = Runtime::new(store, models, RuntimeConfig::default());
    let mut r = role("small/m");
    r.model.escalate = Some("big/m".into());
    for id in ["a1", "a2"] {
        runtime
            .spawn_agent(AgentSetup {
                agent: agent(id),
                role: r.clone(),
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    let role_id = r.id.clone();
    assert_eq!(
        runtime.least_busy(&role_id).unwrap().as_str(),
        "a1",
        "都空闲时取 id 最小的"
    );

    let mut rx = runtime.subscribe();
    runtime
        .send(&"a1".into(), ThreadId::new(), human(), "普通问题")
        .await
        .unwrap();
    assert_eq!(runtime.least_busy(&role_id).unwrap().as_str(), "a2", "a1 手上有活");
    until_turn_end(&mut rx).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(runtime.least_busy(&role_id).unwrap().as_str(), "a1", "做完后计数归零");

    runtime
        .send_with(&"a2".into(), ThreadId::new(), human(), "难题", true)
        .await
        .unwrap();
    let events = until_turn_end(&mut rx).await;
    assert!(matches!(events.last(), Some(RuntimeEvent::TurnFinished { .. })));
    assert_eq!(big.requests().len(), 1);
    assert_eq!(big.requests()[0].model, "m");
    assert_eq!(small.requests().len(), 1);
    assert!(runtime.least_busy(&"nobody".into()).is_none());
}

#[tokio::test]
async fn long_history_is_compacted_into_a_summary() {
    let config = RuntimeConfig {
        context_budget_chars: 400,
        ..RuntimeConfig::default()
    };
    let f = fixture(
        vec![
            ScriptedTurn::Text("第一轮回复".into()),
            ScriptedTurn::Text("摘要：用户要 CPI 点评，已交初稿".into()),
            ScriptedTurn::Text("第二轮回复".into()),
        ],
        config,
    )
    .await;
    f.spawn("a1", false);
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    let long = "数据".repeat(250);
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), long.clone())
        .await
        .unwrap();
    until_turn_end(&mut rx).await;
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), "再补一段 PPI")
        .await
        .unwrap();
    let events = until_turn_end(&mut rx).await;
    // 摘要不广播流式文字。
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, RuntimeEvent::Delta { text, .. } if text.contains("摘要")))
    );

    let stored = f.runtime.store().thread_messages(&thread, None, 20).await.unwrap();
    let summary = stored
        .iter()
        .find_map(|m| match &m.body {
            Body::Summary { text, covers_through } => Some((text.clone(), covers_through.clone())),
            _ => None,
        })
        .expect("应存了一段摘要");
    assert_eq!(summary.0, "摘要：用户要 CPI 点评，已交初稿");
    assert_eq!(summary.1, stored[0].id, "摘要覆盖到那条长消息");

    let second = stored
        .iter()
        .find(|m| matches!(&m.body, Body::Text { text, .. } if text == "再补一段 PPI"))
        .expect("应存了第二条消息");
    let requests = f.model.requests();
    assert_eq!(requests.len(), 3);
    let ChatMessage::User { content, .. } = &requests[1].messages[1] else {
        panic!("压缩请求应把对话记录作为用户消息")
    };
    assert!(content.contains(&long) && !content.contains("第一轮回复"), "{content}");
    assert!(requests[1].tools.is_empty());
    assert_eq!(
        requests[2].messages[1..],
        [
            ChatMessage::user("[之前对话的摘要]\n摘要：用户要 CPI 点评，已交初稿"),
            ChatMessage::Assistant {
                content: Some("第一轮回复".into()),
                tool_calls: Vec::new(),
            },
            ChatMessage::user(format!("[{}] 再补一段 PPI", prompt::sent_at(second.at_ms, 0))),
        ]
    );
}

mod interleaved_tools {
    use super::*;
    use ip_core::Message;

    fn tool(thread: &ThreadId, who: &str, id: &str, result: Option<(bool, &str)>) -> Message {
        let body = match result {
            Some((ok, output)) => Body::ToolResult {
                call_id: id.into(),
                ok,
                output: output.into(),
            },
            None => Body::ToolCall {
                call_id: id.into(),
                name: "test".into(),
                input: serde_json::json!({}),
            },
        };
        Message {
            body,
            ..Message::text(thread.clone(), Author::Agent { agent_id: who.into() }, "")
        }
    }

    #[tokio::test]
    async fn question_during_approval_keeps_the_real_denial_on_both_turns() {
        use crate::action_approval_tests::{choose, next_card, shell, tool_result};

        let mut config = memory_off();
        config
            .action_approvals
            .roles
            .insert("researcher".into(), vec!["shell(*)".into()]);
        let f = fixture(
            vec![
                shell("echo example"),
                ScriptedTurn::Text("没有执行".into()),
                ScriptedTurn::Text("收到".into()),
            ],
            config,
        )
        .await;
        f.spawn("a1", true);
        let mut rx = f.runtime.subscribe();
        let t = ThreadId::new();
        let id = "a1".into();
        f.runtime.send(&id, t.clone(), human(), "执行").await.unwrap();
        let card = next_card(&mut rx).await;
        // 用待审批卡片固定交错顺序，不依赖计时或外部程序。
        f.runtime.send(&id, t.clone(), human(), "追加问题").await.unwrap();
        assert!(choose(&f.runtime, &card, ip_core::ACTION_DENY).await);
        for _ in 0..2 {
            let events = until_turn_end(&mut rx).await;
            assert!(
                matches!(events.last(), Some(RuntimeEvent::TurnFinished { .. })),
                "{events:?}"
            );
        }
        let (ok, reason) = tool_result(&f.runtime, &t).await;
        assert!(!ok);
        let requests = f.model.requests();
        assert_eq!(requests.len(), 3);
        for req in &requests[1..] {
            let messages = &req.messages;
            let pos = messages
                .iter()
                .position(|m| matches!(m, ChatMessage::Assistant {tool_calls, ..} if !tool_calls.is_empty()))
                .unwrap();
            assert_eq!(
                messages[pos + 1],
                ChatMessage::Tool {
                    tool_call_id: "c1".into(),
                    content: format!("[失败] {reason}"),
                }
            );
            assert_eq!(
                messages
                    .iter()
                    .filter(|m| matches!(m, ChatMessage::Tool { .. }))
                    .count(),
                1
            );
            assert!(matches!(&messages[pos+2], ChatMessage::User {content, ..} if content.ends_with("追加问题")));
        }
    }

    #[tokio::test]
    async fn replay_moves_interjections_after_results_without_rewriting_history() {
        let f = fixture(vec![ScriptedTurn::Text("继续".into())], memory_off()).await;
        let t = ThreadId::new();
        let history = [
            tool(&t, "a1", "x", None),
            Message::text(t.clone(), human(), "追问"),
            tool(&t, "a1", "y", None),
            tool(&t, "a1", "x", Some((true, "已完成"))),
            Message::notice(t.clone(), Notice::TaskReport, "同事回报"),
            tool(&t, "a1", "y", Some((false, "实际错误"))),
        ];
        for msg in &history {
            f.runtime.store().append_message(msg.clone()).await.unwrap();
        }
        f.spawn("a1", false);
        let mut rx = f.runtime.subscribe();
        f.runtime
            .send(&"a1".into(), t.clone(), human(), "下一轮")
            .await
            .unwrap();
        until_turn_end(&mut rx).await;
        let requests = f.model.requests();
        let messages = &requests[0].messages;
        let start = messages
            .iter()
            .position(|m| matches!(m, ChatMessage::Assistant { .. }))
            .unwrap();
        let [
            ChatMessage::Assistant { tool_calls, .. },
            ChatMessage::Tool {
                tool_call_id: x,
                content: first,
            },
            ChatMessage::Tool {
                tool_call_id: y,
                content: second,
            },
            ChatMessage::User { content: question, .. },
            ChatMessage::User { content: report, .. },
            ChatMessage::User { content: next, .. },
        ] = &messages[start..]
        else {
            panic!("{messages:?}")
        };
        assert_eq!(tool_calls.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["x", "y"]);
        assert_eq!((x.as_str(), first.as_str()), ("x", "已完成"));
        assert_eq!((y.as_str(), second.as_str()), ("y", "[失败] 实际错误"));
        assert!(question.ends_with("追问") && report.ends_with("同事回报") && next.ends_with("下一轮"));
        let stored = f.runtime.store().thread_messages(&t, None, 20).await.unwrap();
        assert_eq!(&stored[..history.len()], &history);
    }

    #[test]
    fn overlapping_batches_keep_both_authors_whole_at_every_cut() {
        let t = ThreadId::new();
        let history = [
            Message::text(t.clone(), human(), "x".repeat(100)),
            tool(&t, "a", "x", None),
            tool(&t, "b", "x", None),
            Message::text(t.clone(), human(), "追问"),
            tool(&t, "a", "x", Some((true, "甲"))),
            tool(&t, "b", "x", Some((true, "乙"))),
            Message::text(t.clone(), human(), "继续"),
        ];
        for keep in 1..=15 {
            assert_eq!(prompt::compaction_range(&history, keep), Some(0..1), "keep={keep}");
        }
        let notes = [(history[1].id.as_str(), "更新")];
        let out = prompt::history_with_notes(&agent("a"), &history, 0, &prompt::Files::default(), &notes);
        assert!(matches!(&out[2], ChatMessage::Tool { content, .. } if content == "甲"));
        assert_eq!(out[3], ChatMessage::user("更新"));
        assert!(matches!(&out[4], ChatMessage::User {content, ..} if content.ends_with("追问")));
        assert_eq!(out.len(), 6);
    }

    #[test]
    fn orphans_duplicates_and_reused_ids_do_not_leak_between_batches() {
        let t = ThreadId::new();
        let history = [
            Message::text(t.clone(), human(), "摘要之后"),
            tool(&t, "a", "x", Some((true, "旧结果"))),
            tool(&t, "a", "x", None),
            Message::text(t.clone(), Author::Agent { agent_id: "a".into() }, "重试"),
            tool(&t, "a", "x", None),
            tool(&t, "a", "x", Some((true, "新结果"))),
            tool(&t, "a", "x", Some((true, "重复"))),
        ];
        let out = prompt::history(&agent("a"), &history, 0);
        assert_eq!(out.len(), 5, "{out:?}");
        assert!(matches!(&out[2], ChatMessage::Tool {content, ..} if content == "[失败] 工具没有返回结果"));
        assert!(matches!(&out[4], ChatMessage::Tool {content, ..} if content == "新结果"));
    }
}

#[test]
fn compaction_range_keeps_tool_results_with_their_calls() {
    let thread = ThreadId::new();
    let me = Author::Agent { agent_id: "a1".into() };
    let msgs = vec![
        ip_core::Message::text(thread.clone(), human(), "x".repeat(50)),
        ip_core::Message {
            body: Body::ToolCall {
                call_id: "c1".into(),
                name: "shell".into(),
                input: serde_json::json!({}),
            },
            ..ip_core::Message::text(thread.clone(), me.clone(), "")
        },
        ip_core::Message {
            body: Body::ToolResult {
                call_id: "c1".into(),
                ok: true,
                output: "y".repeat(10),
            },
            ..ip_core::Message::text(thread.clone(), me.clone(), "")
        },
        ip_core::Message::text(thread.clone(), me, "完成"),
    ];
    // 保留 15 字：只够最后两条，切点落在工具结果上，要往前挪到调用之前。
    assert_eq!(prompt::compaction_range(&msgs, 15), Some(0..1));
    assert_eq!(prompt::compaction_range(&msgs, 1000), None);
}

#[tokio::test]
async fn agents_create_and_update_tasks_with_tools() {
    let create = ToolCall {
        id: "c1".into(),
        name: "create_task".into(),
        arguments: r#"{"title": "整理 PPI 数据", "assignee": "a2"}"#.into(),
    };
    let bad = ToolCall {
        id: "c2".into(),
        name: "create_task".into(),
        arguments: r#"{"title": "x", "assignee": "nobody"}"#.into(),
    };
    let list = ToolCall {
        id: "c3".into(),
        name: "list_tasks".into(),
        arguments: r#"{"all": true}"#.into(),
    };
    let f = fixture(
        vec![
            ScriptedTurn::ToolCalls(vec![create, bad, list]),
            ScriptedTurn::Text("已派给同事".into()),
        ],
        RuntimeConfig::default(),
    )
    .await;
    f.spawn("a1", false);
    f.spawn("a2", false);
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), "把 PPI 数据交给同事整理")
        .await
        .unwrap();
    let events = until_agent_turn_end(&mut rx, "a1").await;
    let changed: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            RuntimeEvent::TaskChanged { task } => Some(task.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(changed.len(), 1);
    let task = &changed[0];
    assert_eq!(task.assignee, Some("a2".into()));
    assert_eq!(task.role, Some("researcher".into()));
    assert_eq!(task.origin_thread_id, Some(thread.clone()));
    assert!(
        task.thread_id.is_some() && task.thread_id != Some(thread.clone()),
        "负责人另开对话"
    );
    assert_eq!(task.created_by, Author::Agent { agent_id: "a1".into() });

    let stored = f.runtime.store().thread_messages(&thread, None, 20).await.unwrap();
    let results: Vec<(bool, &str)> = stored
        .iter()
        .filter_map(|m| match &m.body {
            Body::ToolResult { ok, output, .. } => Some((*ok, output.as_str())),
            _ => None,
        })
        .collect();
    assert!(results[0].0 && results[0].1.contains("负责人：a2"), "{results:?}");
    assert!(
        !results[1].0 && results[1].1.contains("员工 nobody 不存在"),
        "{results:?}"
    );
    assert!(results[2].1.contains("整理 PPI 数据"), "{results:?}");

    let ChatMessage::System { content } = &f.model.requests()[0].messages[0] else {
        panic!("首条应是系统提示词")
    };
    assert!(
        content.contains("# 同事") && content.contains("员工a2（id: a2，岗位：宏观研究员）"),
        "{content}"
    );
}

/// 协调员派活 → 负责人在自己的对话里收到任务 → 交回结论 → 协调员被叫回来汇总。
#[tokio::test]
async fn delegated_task_reports_back_to_the_coordinator() {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let create = ToolCall {
        id: "c1".into(),
        name: "create_task".into(),
        arguments: r#"{"title": "查 10 月 CPI", "description": "要同比", "assignee": "w1"}"#.into(),
    };
    let coord_model = Arc::new(ScriptedModel::new([
        ScriptedTurn::ToolCalls(vec![create]),
        ScriptedTurn::Text("已派给研究员".into()),
        ScriptedTurn::Text("汇总：10 月 CPI 同比 +0.3%".into()),
    ]));
    let worker_model = Arc::new(ScriptedModel::new([ScriptedTurn::Text("收到，在查".into())]));
    let mut models = ModelRegistry::new();
    models.insert("coord", coord_model.clone());
    models.insert("work", worker_model.clone());
    let runtime = Runtime::new(store, models, RuntimeConfig::default());
    let mut coordinator = role("coord/m");
    coordinator.id = "coordinator".into();
    for (id, r) in [("c1", coordinator), ("w1", role("work/m"))] {
        runtime
            .spawn_agent(AgentSetup {
                agent: Agent {
                    id: id.into(),
                    role: r.id.clone(),
                    name: format!("员工{id}"),
                    celestial_style: None,
                    ..Default::default()
                },
                role: r,
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    let mut rx = runtime.subscribe();
    let origin = ThreadId::new();
    runtime
        .send(&"c1".into(), origin.clone(), human(), "查一下 10 月 CPI")
        .await
        .unwrap();
    let mut events = until_agent_turn_end(&mut rx, "c1").await;
    let task = events
        .iter()
        .find_map(|e| match e {
            RuntimeEvent::TaskChanged { task } => Some(task.clone()),
            _ => None,
        })
        .expect("应建了任务");
    if !events
        .iter()
        .any(|e| matches!(e, RuntimeEvent::TurnFinished { agent_id, .. } if agent_id.as_str() == "w1"))
    {
        events = until_agent_turn_end(&mut rx, "w1").await;
    }
    drop(events);

    let work_thread = task.thread_id.clone().unwrap();
    let work = runtime.store().thread_messages(&work_thread, None, 10).await.unwrap();
    let Body::Text { text, .. } = &work[0].body else {
        panic!()
    };
    assert!(
        text.contains("你被分派了任务「查 10 月 CPI」") && text.contains("说明：要同比"),
        "{text}"
    );
    assert_eq!(work[0].notice, Some(ip_core::Notice::TaskBrief));
    assert!(text.contains("派活人：员工c1"), "{text}");
    assert_eq!(work[1].author, Author::Agent { agent_id: "w1".into() });

    // 负责人交回结论（在真实运行里由它调用 update_task）。
    let done = runtime
        .update_task(
            &task.id,
            crate::TaskUpdate {
                status: Some(ip_core::TaskStatus::Done),
                result: Some("10 月 CPI 同比 +0.3%".into()),
                ..Default::default()
            },
            &Author::Agent { agent_id: "w1".into() },
        )
        .await
        .unwrap();
    assert_eq!(done.result.as_deref(), Some("10 月 CPI 同比 +0.3%"));
    until_agent_turn_end(&mut rx, "c1").await;

    let back = runtime.store().thread_messages(&origin, None, 20).await.unwrap();
    let texts: Vec<String> = back
        .iter()
        .filter_map(|m| match &m.body {
            Body::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 4, "{texts:?}");
    assert!(
        texts[2].contains("已完成") && texts[2].contains("结果：10 月 CPI 同比 +0.3%"),
        "{texts:?}"
    );
    let notices: Vec<_> = back.iter().filter_map(|m| m.notice).collect();
    assert_eq!(notices, [ip_core::Notice::TaskReport], "只有任务回报是系统消息");
    assert_eq!(texts[3], "汇总：10 月 CPI 同比 +0.3%");
    assert_eq!(coord_model.requests().len(), 3);

    // 再改一次已结束的任务不会重复回报。
    runtime
        .update_task(
            &task.id,
            crate::TaskUpdate {
                status: Some(ip_core::TaskStatus::Done),
                ..Default::default()
            },
            &Author::human("张三"),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        runtime.store().thread_messages(&origin, None, 20).await.unwrap().len(),
        back.len()
    );
}

#[tokio::test]
async fn delegation_cannot_loop() {
    let config = RuntimeConfig {
        max_delegation_depth: 2,
        ..RuntimeConfig::default()
    };
    let f = fixture(vec![ScriptedTurn::Text("好".into())], config).await;
    f.spawn("a1", false);
    f.spawn("a2", false);
    let by = |id: &str| Author::Agent { agent_id: id.into() };
    let new = |assignee: &str, origin: Option<ThreadId>| crate::NewTask {
        title: "活".into(),
        assignee: Some(assignee.into()),
        origin_thread_id: origin,
        ..Default::default()
    };

    let err = f.runtime.create_task(new("a1", None), by("a1")).await.unwrap_err();
    assert!(err.to_string().contains("派给自己"), "{err}");

    let top = f
        .runtime
        .create_task(new("a2", Some(ThreadId::new())), by("a1"))
        .await
        .unwrap();
    assert_eq!(top.depth, 1);
    // a2 在执行对话里再派给 a1：第 2 层，允许。
    let second = f
        .runtime
        .create_task(new("a1", top.thread_id.clone()), by("a2"))
        .await
        .unwrap();
    assert_eq!(second.depth, 2);
    // a1 再往下派：超过上限。
    let err = f
        .runtime
        .create_task(new("a2", second.thread_id.clone()), by("a1"))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("第 2 层"), "{err}");
}

/// 宏观研报样板流程：查数据 → 写报告到工作目录 → 回复。数据工具按岗位开放，结果带来源和截至日期。
#[tokio::test]
async fn researcher_pulls_data_and_writes_a_report() {
    let call = |id: &str, name: &str, args: serde_json::Value| ToolCall {
        id: id.into(),
        name: name.into(),
        arguments: args.to_string(),
    };
    let turns = vec![
        ScriptedTurn::ToolCalls(vec![call(
            "c1",
            "data_series",
            serde_json::json!({"series": "demo/cn_cpi_yoy", "start": "2026-08"}),
        )]),
        ScriptedTurn::ToolCalls(vec![call(
            "c2",
            "write_file",
            serde_json::json!({"path": "reports/2026-11-10-cpi.md", "content": "# CPI 点评\n结论：基于示例数据，仅供演示。\n"}),
        )]),
        ScriptedTurn::Text("报告已写好：reports/2026-11-10-cpi.md".into()),
    ];
    let f = fixture(turns, RuntimeConfig::default()).await;
    let mut sources = std::collections::BTreeMap::new();
    sources.insert(
        "demo".to_string(),
        ip_data::SourceConfig {
            kind: ip_data::SourceKind::CsvDir,
            path: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/macro-data"),
            roles: vec!["researcher".into()],
        },
    );
    let data = Arc::new(ip_data::DataHub::open(&sources, std::path::Path::new("/")).unwrap());
    f.runtime
        .spawn_agent(AgentSetup {
            agent: agent("a1"),
            role: role("fake/m"),
            toolbox: Some(Toolbox::new(f.workspace.path(), Sandbox::None, Limits::default()).unwrap()),
            mcp: None,
            data: Some(data),
            engine: None,
        })
        .unwrap();
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), "点评一下最近的 CPI")
        .await
        .unwrap();
    until_turn_end(&mut rx).await;

    let tools: Vec<String> = f.model.requests()[0].tools.iter().map(|t| t.name.clone()).collect();
    assert!(
        tools.contains(&"data_catalog".into()) && tools.contains(&"data_series".into()),
        "{tools:?}"
    );
    let stored = f.runtime.store().thread_messages(&thread, None, 20).await.unwrap();
    let data_result = stored
        .iter()
        .find_map(|m| match &m.body {
            Body::ToolResult { call_id, ok, output } if call_id == "c1" => Some((*ok, output.clone())),
            _ => None,
        })
        .unwrap();
    assert!(data_result.0, "{}", data_result.1);
    assert!(
        data_result.1.contains("来源：示例数据（虚构") && data_result.1.contains("数据截至 2026-10"),
        "{}",
        data_result.1
    );
    assert_eq!(data_result.1.matches("\n2026-").count(), 3, "{}", data_result.1);
    let report = std::fs::read_to_string(f.workspace.path().join("reports/2026-11-10-cpi.md")).unwrap();
    assert!(report.contains("仅供演示"));
}

/// 一次派出多个任务时，等最后一个有结果才叫回协调员（只调一次模型）；受阻的立即叫回。
#[tokio::test]
async fn coordinator_wakes_once_all_tasks_are_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let create = |id: &str, title: &str| ToolCall {
        id: id.into(),
        name: "create_task".into(),
        arguments: serde_json::json!({"title": title, "assignee": "w1"}).to_string(),
    };
    let coord_model = Arc::new(ScriptedModel::new([
        ScriptedTurn::ToolCalls(vec![
            create("c1", "查 CPI"),
            create("c2", "查 PPI"),
            create("c3", "查 PMI"),
        ]),
        ScriptedTurn::Text("已派出三个任务".into()),
        ScriptedTurn::Text("PMI 受阻，改派".into()),
        ScriptedTurn::Text("汇总".into()),
    ]));
    let worker_model = Arc::new(ScriptedModel::new([ScriptedTurn::Text("收到".into())]));
    let mut models = ModelRegistry::new();
    models.insert("coord", coord_model.clone());
    models.insert("work", worker_model);
    let runtime = Runtime::new(store, models, RuntimeConfig::default());
    let mut coordinator = role("coord/m");
    coordinator.id = "coordinator".into();
    for (id, r) in [("c1", coordinator), ("w1", role("work/m"))] {
        runtime
            .spawn_agent(AgentSetup {
                agent: Agent {
                    id: id.into(),
                    role: r.id.clone(),
                    name: format!("员工{id}"),
                    celestial_style: None,
                    ..Default::default()
                },
                role: r,
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    let mut rx = runtime.subscribe();
    let origin = ThreadId::new();
    runtime
        .send(&"c1".into(), origin.clone(), human(), "看看通胀和景气")
        .await
        .unwrap();
    until_agent_turn_end(&mut rx, "c1").await;
    let tasks = runtime.store().tasks_from_thread(&origin).await.unwrap();
    assert_eq!(
        tasks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["查 CPI", "查 PPI", "查 PMI"]
    );
    let w1 = Author::Agent { agent_id: "w1".into() };
    let set = |status| crate::TaskUpdate {
        status: Some(status),
        result: Some("结果".into()),
        ..Default::default()
    };
    let calls = || coord_model.requests().len();
    assert_eq!(calls(), 2);

    runtime
        .update_task(&tasks[0].id, set(ip_core::TaskStatus::Done), &w1)
        .await
        .unwrap();
    // 受阻：立即叫回。
    runtime
        .update_task(&tasks[2].id, set(ip_core::TaskStatus::Blocked), &w1)
        .await
        .unwrap();
    until_agent_turn_end(&mut rx, "c1").await;
    assert_eq!(calls(), 3, "第一个完成时不叫回，受阻时叫回一次");
    runtime
        .update_task(&tasks[1].id, set(ip_core::TaskStatus::Done), &w1)
        .await
        .unwrap();
    until_agent_turn_end(&mut rx, "c1").await;
    assert_eq!(calls(), 4, "最后一个有结果时叫回");

    let texts: Vec<String> = runtime
        .store()
        .thread_messages(&origin, None, 50)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|m| match m.body {
            Body::Text { text, .. } if m.author == Author::System => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        texts[0].contains("「查 CPI」") && texts[0].contains("还有 2 个任务在进行"),
        "{texts:?}"
    );
    assert!(
        texts[1].contains("「查 PMI」") && texts[1].contains("受阻") && !texts[1].contains("还有"),
        "{texts:?}"
    );
    assert!(
        texts[2].contains("「查 PPI」") && !texts[2].contains("还有"),
        "{texts:?}"
    );
}

/// 岗位每日预算：按价格记账，用满后不再调用模型；账本存进数据库，重启后仍然有效。
#[tokio::test]
async fn daily_budget_stops_the_role_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let usage = ip_models::Usage {
        prompt_tokens: 60,
        completion_tokens: 40,
        cached_tokens: 0,
        cache_write_tokens: 0,
    };
    let setup = |runtime: &Runtime| {
        let mut r = role("fake/m");
        r.budget_per_day_usd = Some(0.000_15);
        runtime
            .spawn_agent(AgentSetup {
                agent: agent("a1"),
                role: r,
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    };
    let make = async || {
        let mut models = ModelRegistry::new();
        let model = ScriptedModel::new([ScriptedTurn::Text("好的".into())]).with_usage(usage);
        models.insert("fake", Arc::new(model));
        // 每百万 token 1 美元：一次调用 100 token = 0.0001 美元。
        models.set_price(
            "fake/m",
            ip_models::Price {
                input: 1.0,
                cached_input: None,
                output: 1.0,
                cache_write: None,
            },
        );
        let runtime = Runtime::new(
            ip_store::testing::store_at(dir.path().join("ip.db")).await,
            models,
            RuntimeConfig::default(),
        );
        setup(&runtime);
        runtime
    };

    let runtime = make().await;
    let mut rx = runtime.subscribe();
    let thread = ThreadId::new();
    let run = async |rt: &Runtime, rx: &mut broadcast::Receiver<RuntimeEvent>| {
        rt.send(&"a1".into(), thread.clone(), human(), "写点东西")
            .await
            .unwrap();
        until_turn_end(rx).await.pop().unwrap()
    };
    let first = run(&runtime, &mut rx).await;
    let RuntimeEvent::TurnFinished { cost_usd, .. } = first else {
        panic!("{first:?}")
    };
    assert!((cost_usd - 0.0001).abs() < 1e-12, "{cost_usd}");
    // 0.0001 < 0.00015，还能再跑一轮；跑完是 0.0002，超了。
    assert!(matches!(
        run(&runtime, &mut rx).await,
        RuntimeEvent::TurnFinished { .. }
    ));
    let RuntimeEvent::TurnFailed { error, .. } = run(&runtime, &mut rx).await else {
        panic!("预算用满后应失败")
    };
    assert!(
        error.contains("今天的模型费用已达上限") && error.contains("宏观研究员"),
        "{error}"
    );
    runtime.shutdown().await;
    drop(runtime);

    // 重启后账本还在。
    let runtime = make().await;
    let mut rx = runtime.subscribe();
    let again = run(&runtime, &mut rx).await;
    assert!(matches!(again, RuntimeEvent::TurnFailed { .. }), "{again:?}");
}

/// token 用量按岗位累计（算缓存命中率用）：没登记价格的模型也记，语义分派单列，重启后还在。
#[tokio::test]
async fn token_usage_is_tallied_per_role_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let usage = ip_models::Usage {
        prompt_tokens: 1000,
        completion_tokens: 50,
        cached_tokens: 600,
        cache_write_tokens: 0,
    };
    let make = async || {
        let mut models = ModelRegistry::new();
        let model = ScriptedModel::new([ScriptedTurn::Text("好的".into())]).with_usage(usage);
        models.insert("fake", Arc::new(model));
        let runtime = Runtime::new(
            ip_store::testing::store_at(dir.path().join("ip.db")).await,
            models,
            RuntimeConfig::default(),
        );
        runtime
            .spawn_agent(AgentSetup {
                agent: agent("a1"),
                role: role("fake/m"),
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
        runtime
    };
    let role_id = role("fake/m").id;

    let runtime = make().await;
    assert!(runtime.spend_today().await.unwrap().tokens.is_empty());
    let mut rx = runtime.subscribe();
    let thread = ThreadId::new();
    let run = async |rt: &Runtime, rx: &mut broadcast::Receiver<RuntimeEvent>| {
        rt.send(&"a1".into(), thread.clone(), human(), "写点东西")
            .await
            .unwrap();
        until_turn_end(rx).await.pop().unwrap()
    };
    for _ in 0..2 {
        assert!(matches!(
            run(&runtime, &mut rx).await,
            RuntimeEvent::TurnFinished { .. }
        ));
    }
    // 语义分派的用量记在单独一项里；模型没登记价格，不计费。
    assert_eq!(runtime.charge_routing("fake/m", &usage).await.unwrap(), 0.0);

    let today = runtime.spend_today().await.unwrap();
    assert_eq!(
        today.tokens[&role_id],
        ip_models::Usage {
            prompt_tokens: 2000,
            completion_tokens: 100,
            cached_tokens: 1200,
            cache_write_tokens: 0,
        }
    );
    assert_eq!(today.tokens.len(), 1, "{today:?}");
    assert_eq!(today.routing_tokens, usage);
    assert!(today.roles.is_empty() && today.routing_usd == 0.0, "{today:?}");
    runtime.shutdown().await;
    drop(runtime);

    // 重启后接着累计。
    let runtime = make().await;
    let mut rx = runtime.subscribe();
    assert_eq!(
        runtime.spend_today().await.unwrap().tokens[&role_id].prompt_tokens,
        2000
    );
    run(&runtime, &mut rx).await;
    let today = runtime.spend_today().await.unwrap();
    assert_eq!(today.tokens[&role_id].prompt_tokens, 3000);
    assert_eq!(today.tokens[&role_id].cached_tokens, 1800);
    assert_eq!(today.routing_tokens, usage);
}

#[tokio::test]
async fn failed_turn_blocks_the_task() {
    let mut models = ModelRegistry::new();
    models.insert(
        "fake",
        Arc::new(ScriptedModel::new([ScriptedTurn::Text("好的".into())])),
    );
    models.set_price(
        "fake/m",
        ip_models::Price {
            input: 1.0,
            cached_input: None,
            output: 1.0,
            cache_write: None,
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let runtime = Runtime::new(
        ip_store::testing::store_at(dir.path().join("ip.db")).await,
        models,
        RuntimeConfig::default(),
    );
    let mut r = role("fake/m");
    r.budget_per_day_usd = Some(0.0);
    runtime
        .spawn_agent(AgentSetup {
            agent: agent("a1"),
            role: r,
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    let mut rx = runtime.subscribe();
    let origin = ThreadId::new();
    let task = runtime
        .create_task(
            crate::NewTask {
                title: "写周报".into(),
                assignee: Some("a1".into()),
                origin_thread_id: Some(origin.clone()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    assert!(matches!(
        until_turn_end(&mut rx).await.pop(),
        Some(RuntimeEvent::TurnFailed { .. })
    ));

    // 任务不再挂着：标为受阻，原因写进结果，派活的对话收到通知。
    let task = runtime.store().task(&task.id).await.unwrap().unwrap();
    assert_eq!(task.status, ip_core::TaskStatus::Blocked);
    assert!(
        task.result.as_deref().unwrap().contains("今天的模型费用已达上限"),
        "{task:?}"
    );
    let back = runtime.store().thread_messages(&origin, None, 10).await.unwrap();
    assert!(
        back.iter()
            .any(|m| format!("{:?}", m.body).contains("受阻") && format!("{:?}", m.body).contains("需要人处理")),
        "{back:?}"
    );
    // 执行对话里的失败说明带上类型，外部渠道据此只转发这一种系统消息。
    let work = runtime
        .store()
        .thread_messages(task.thread_id.as_ref().unwrap(), None, 10)
        .await
        .unwrap();
    assert!(
        work.iter().any(|m| m.notice == Some(ip_core::Notice::TurnFailed)
            && matches!(&m.body, Body::Text { text, .. } if text.contains("的这轮工作失败"))),
        "{work:?}"
    );
}

/// #111 第 1 条：同一个任务同时被设成 done 和 cancelled，只回报一次；两个字段同时改，两边都留下。
#[tokio::test]
async fn concurrent_task_updates_do_not_overwrite_or_report_twice() {
    use ip_core::TaskStatus::*;
    let dir = tempfile::tempdir().unwrap();
    let runtime = Runtime::new(
        ip_store::testing::store_at(dir.path().join("ip.db")).await,
        ModelRegistry::new(),
        RuntimeConfig::default(),
    );
    let origin = ThreadId::new();
    let mut tasks = Vec::new();
    for i in 0..12 {
        let task = runtime
            .create_task(
                crate::NewTask {
                    title: format!("任务{i:02}"),
                    origin_thread_id: Some(origin.clone()),
                    ..Default::default()
                },
                human(),
            )
            .await
            .unwrap();
        tasks.push(task);
    }
    let set = |status| crate::TaskUpdate {
        status: Some(status),
        ..Default::default()
    };
    let me = human();
    for task in &tasks {
        let (a, b) = tokio::join!(
            runtime.update_task(&task.id, set(Done), &me),
            runtime.update_task(&task.id, set(Cancelled), &me),
        );
        a.unwrap();
        b.unwrap();
    }
    let reports: Vec<String> = runtime
        .store()
        .thread_messages(&origin, None, 200)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|m| match m.body {
            Body::Text { text, .. } if m.author == Author::System => Some(text),
            _ => None,
        })
        .collect();
    for task in &tasks {
        let n = reports
            .iter()
            .filter(|t| t.contains(&format!("「{}」", task.title)))
            .count();
        assert_eq!(n, 1, "{}: {reports:?}", task.title);
    }

    // 一边改标题，一边写结果：两次修改都在，谁也没盖掉谁。
    let task = runtime
        .create_task(
            crate::NewTask {
                title: "旧标题".into(),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        runtime.update_task(
            &task.id,
            crate::TaskUpdate {
                title: Some("新标题".into()),
                ..Default::default()
            },
            &me,
        ),
        runtime.update_task(
            &task.id,
            crate::TaskUpdate {
                result: Some("结论".into()),
                ..Default::default()
            },
            &me,
        ),
    );
    a.unwrap();
    b.unwrap();
    let task = runtime.store().task(&task.id).await.unwrap().unwrap();
    assert_eq!((task.title.as_str(), task.result.as_deref()), ("新标题", Some("结论")));
}

/// #111 第 1 条：员工这一轮失败时，任务已经被人改派给别人，就不能再被旧负责人标成受阻。
#[tokio::test]
async fn failure_of_a_former_assignee_does_not_block_a_reassigned_task() {
    use ip_core::TaskStatus::*;
    let dir = tempfile::tempdir().unwrap();
    let runtime = Runtime::new(
        ip_store::testing::store_at(dir.path().join("ip.db")).await,
        ModelRegistry::new(),
        RuntimeConfig::default(),
    );
    let origin = ThreadId::new();
    let mut task = runtime
        .create_task(
            crate::NewTask {
                title: "写周报".into(),
                origin_thread_id: Some(origin.clone()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    // 模拟人已经把任务改派给 a2（直接写库，不叫醒员工）。
    task.assignee = Some("a2".into());
    task.status = InProgress;
    runtime.store().put_task(task.clone()).await.unwrap();

    runtime
        .shared
        .fail_task(&task.id, &"a1".into(), "a1 的工作中断".into())
        .await
        .unwrap();
    let now = runtime.store().task(&task.id).await.unwrap().unwrap();
    assert_eq!(now.status, InProgress, "旧负责人失败不改别人的任务");
    assert!(now.result.is_none());

    runtime
        .shared
        .fail_task(&task.id, &"a2".into(), "a2 的工作中断".into())
        .await
        .unwrap();
    let now = runtime.store().task(&task.id).await.unwrap().unwrap();
    assert_eq!(now.status, Blocked);
    assert_eq!(now.result.as_deref(), Some("a2 的工作中断"));
    let back = runtime.store().thread_messages(&origin, None, 10).await.unwrap();
    assert_eq!(
        back.iter().filter(|m| m.author == Author::System).count(),
        1,
        "{back:?}"
    );
}

/// 运维测试岗位的流程骨架：跑测试失败 → 最小修改 → 复跑通过 → 写报告。用的是 examples/ops-demo。
#[tokio::test]
async fn ops_reproduces_fixes_and_verifies() {
    let call = |id: &str, name: &str, args: serde_json::Value| {
        ScriptedTurn::ToolCalls(vec![ToolCall {
            id: id.into(),
            name: name.into(),
            arguments: args.to_string(),
        }])
    };
    let turns = vec![
        call("c1", "shell", serde_json::json!({"command": "sh test.sh"})),
        call(
            "c2",
            "edit_file",
            serde_json::json!({"path": "growth.sh", "old_string": "(c - p) / c * 100", "new_string": "(c - p) / p * 100"}),
        ),
        call("c3", "shell", serde_json::json!({"command": "sh test.sh"})),
        call(
            "c4",
            "write_file",
            serde_json::json!({"path": "reports/2026-11-10-growth.md", "content": "# 同比增速计算错误\n结论：分母用错，已修复，测试全部通过。\n"}),
        ),
        ScriptedTurn::Text("已修复，报告见 reports/2026-11-10-growth.md".into()),
    ];
    let f = fixture(turns, RuntimeConfig::default()).await;
    let demo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/ops-demo");
    for file in ["growth.sh", "test.sh"] {
        std::fs::copy(demo.join(file), f.workspace.path().join(file)).unwrap();
    }
    f.spawn("a1", true);
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), "跑一下测试，有问题就修")
        .await
        .unwrap();
    until_turn_end(&mut rx).await;

    let stored = f.runtime.store().thread_messages(&thread, None, 30).await.unwrap();
    let result = |id: &str| {
        stored
            .iter()
            .find_map(|m| match &m.body {
                Body::ToolResult { call_id, output, .. } if call_id == id => Some(output.clone()),
                _ => None,
            })
            .unwrap()
    };
    let before = result("c1");
    assert!(before.contains("FAIL growth(110, 100) = 9.1"), "{before}");
    let after = result("c3");
    assert!(
        !after.contains("FAIL") && after.matches("ok   ").count() == 4,
        "{after}"
    );
    let fixed = std::fs::read_to_string(f.workspace.path().join("growth.sh")).unwrap();
    assert!(fixed.contains("/ p * 100"));
    assert!(f.workspace.path().join("reports/2026-11-10-growth.md").exists());
}

/// 经 MCP 服务端开放给外部引擎的工具：组织工具和本岗位的数据工具，不含 shell 和文件工具（D-19）；
/// 调用以令牌对应的员工身份执行。
#[tokio::test]
async fn turn_tokens_expose_org_and_data_tools_but_not_workspace_tools() {
    use ip_mcp::server::TurnTools;

    let f = fixture(vec![], RuntimeConfig::default()).await;
    let mut sources = std::collections::BTreeMap::new();
    sources.insert(
        "demo".to_string(),
        ip_data::SourceConfig {
            kind: ip_data::SourceKind::CsvDir,
            path: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/macro-data"),
            roles: vec!["researcher".into()],
        },
    );
    let data = Arc::new(ip_data::DataHub::open(&sources, std::path::Path::new("/")).unwrap());
    f.runtime
        .spawn_agent(AgentSetup {
            agent: agent("a1"),
            role: role("fake/m"),
            toolbox: Some(Toolbox::new(f.workspace.path(), Sandbox::None, Limits::default()).unwrap()),
            mcp: None,
            data: Some(data),
            engine: None,
        })
        .unwrap();
    let thread = ThreadId::new();
    let token = f
        .runtime
        .grant_turn(&"a1".into(), &thread, Duration::from_secs(60))
        .unwrap();

    let names: Vec<String> = f.runtime.specs(&token).unwrap().into_iter().map(|t| t.name).collect();
    for want in [
        "create_task",
        "update_task",
        "list_tasks",
        "ask_human",
        "data_catalog",
        "data_series",
    ] {
        assert!(names.iter().any(|n| n == want), "缺 {want}：{names:?}");
    }
    for unwanted in ["shell", "read_file", "write_file", "edit_file"] {
        assert!(!names.iter().any(|n| n == unwanted), "不该有 {unwanted}：{names:?}");
    }

    let out = f
        .runtime
        .call(
            &token,
            "data_series",
            r#"{"series": "demo/cn_cpi_yoy", "start": "2026-08"}"#.into(),
        )
        .await
        .unwrap();
    assert!(out.ok, "{}", out.output);
    let out = f
        .runtime
        .call(&token, "write_file", r#"{"path": "x.txt", "content": "x"}"#.into())
        .await
        .unwrap();
    assert!(!out.ok && !f.workspace.path().join("x.txt").exists(), "{}", out.output);

    f.runtime.end_turn(&token, Duration::ZERO);
    assert!(f.runtime.specs(&token).is_none());
    assert!(f.runtime.call(&token, "list_tasks", "{}".into()).await.is_none());
}

/// 取这一轮发给假模型的系统提示词。
async fn system_prompt_of_one_turn(f: &Fixture) -> String {
    let before = f.model.requests().len();
    let mut rx = f.runtime.subscribe();
    f.runtime
        .send(&"a1".into(), ThreadId::new(), human(), "写一份 CPI 点评")
        .await
        .unwrap();
    until_turn_end(&mut rx).await;
    let ChatMessage::System { content } = &f.model.requests()[before].messages[0] else {
        panic!("第一条应该是系统提示词");
    };
    content.clone()
}

#[tokio::test]
async fn notes_and_role_memory_are_added_to_the_system_prompt() {
    use crate::memory::{self, Layer, MemoryConfig};

    let config = RuntimeConfig {
        org_prompt: "公司规则：结论先行。".into(),
        memory: MemoryConfig {
            enabled: true,
            ..MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    };
    let turns = (0..3).map(|_| ScriptedTurn::Text("好".into())).collect();
    let f = fixture(turns, config).await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role = "researcher".into();

    // 什么都没写时，提示词和原来一样。
    let plain = system_prompt_of_one_turn(&f).await;
    assert!(!plain.contains("决策者笔记") && !plain.contains("岗位记忆"), "{plain}");

    memory::put(store, Layer::Notes, &role, "收益率统一写到小数点后两位。", 1)
        .await
        .unwrap();
    memory::put(store, Layer::Summary, &role, "上次有人指出报告漏了数据截至日期。", 2)
        .await
        .unwrap();
    // 别的岗位的内容不能串进来。
    memory::put(store, Layer::Summary, &"ops".into(), "运维岗位的记忆。", 3)
        .await
        .unwrap();

    // 服务不用重启，下一轮就带上；顺序是稳定内容在前，笔记在记忆之前。
    let with = system_prompt_of_one_turn(&f).await;
    assert!(with.starts_with(&plain), "新增的两层要排在原有内容之后，前缀不变");
    let notes_at = with.find("收益率统一写到小数点后两位。").expect("带上决策者笔记");
    let memory_at = with.find("上次有人指出报告漏了数据截至日期。").expect("带上岗位记忆");
    assert!(notes_at < memory_at);
    assert!(with.contains("岗位记忆开始") && with.ends_with("岗位记忆结束 ========="));
    assert!(!with.contains("运维岗位的记忆"));

    // 清空以后不再带。
    memory::put(store, Layer::Summary, &role, "", 4).await.unwrap();
    memory::put(store, Layer::Notes, &role, "  ", 5).await.unwrap();
    assert_eq!(system_prompt_of_one_turn(&f).await, plain);
}

#[tokio::test]
async fn role_memory_is_on_by_default_and_respects_the_switch_roles_and_limits() {
    use crate::memory::{self, Layer, MemoryConfig};

    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let role = "researcher".into();
    memory::put(&store, Layer::Notes, &role, "一二三四五六", 1)
        .await
        .unwrap();
    memory::put(&store, Layer::Summary, &role, "甲乙丙丁戊己", 2)
        .await
        .unwrap();

    // 默认开：两层都带。
    let on = memory::load(&store, &MemoryConfig::default(), &role).await.unwrap();
    assert_eq!(on.notes.as_deref(), Some("一二三四五六"));
    assert_eq!(on.summary.as_deref(), Some("甲乙丙丁戊己"));

    // 关掉：记忆不带，决策者笔记照带。
    let disabled = MemoryConfig {
        enabled: false,
        ..MemoryConfig::default()
    };
    let off = memory::load(&store, &disabled, &role).await.unwrap();
    assert_eq!(off.notes.as_deref(), Some("一二三四五六"));
    assert_eq!(off.summary, None);

    // 只对列出的岗位开。
    let other_role_only = MemoryConfig {
        enabled: true,
        roles: vec!["ops".into()],
        ..MemoryConfig::default()
    };
    assert_eq!(
        memory::load(&store, &other_role_only, &role).await.unwrap().summary,
        None
    );

    // 超过上限的按字（不是字节）截断。
    let small = MemoryConfig {
        enabled: true,
        roles: vec!["researcher".into()],
        notes_max_chars: 2,
        summary_max_chars: 3,
        ..MemoryConfig::default()
    };
    let clipped = memory::load(&store, &small, &role).await.unwrap();
    assert_eq!(clipped.notes.as_deref(), Some("一二"));
    assert_eq!(clipped.summary.as_deref(), Some("甲乙丙"));

    // 写入会留下时间，读回来是原文。
    let entry = memory::get(&store, Layer::Summary, &role).await.unwrap().unwrap();
    assert_eq!((entry.text.as_str(), entry.updated_ms), ("甲乙丙丁戊己", 2));
}

/// 开了记忆的运行时参数：闲置 6 小时后提炼。
/// 固定慢整理与清空的先后顺序。整理占着 pass 时，清空不能抢先拿住 write 挡住员工（#111 第 2 条）。
#[tokio::test]
async fn pending_memory_clear_waits_for_pass_without_blocking_corrections() {
    let f = fixture(vec![], memory_on()).await;
    let me = agent("a1");
    let store = f.runtime.store();
    let thread = ThreadId::new();
    store
        .append_message(ip_core::Message::text(thread.clone(), human(), "记住：显示日期"))
        .await
        .unwrap();
    let note = || crate::memory_tools::call(&f.runtime.shared, &me, &thread, "memory_note", r#"{"text":"显示日期"}"#);

    // 直接持有整理锁模拟慢模型，不发网络请求。先让清空操作实际排队。
    let pass = f.runtime.shared.memory_pass.lock().await;
    let clear = f.runtime.memory_lock();
    tokio::pin!(clear);
    tokio::select! {
        biased;
        _ = &mut clear => panic!("清空应等待整理结束"),
        _ = tokio::task::yield_now() => {}
    }
    let wait = std::time::Duration::from_secs(5);
    let out = tokio::time::timeout(wait, note())
        .await
        .expect("写更正不应等慢模型")
        .unwrap();
    assert!(out.ok, "{out:?}");
    assert_eq!(store.pending_memory_note_count(&me.role).await.unwrap(), 1);
    drop(pass);
    let guard = tokio::time::timeout(wait, clear).await.expect("整理结束后清空应获得锁");
    crate::memory::clear_role(store, &me.role, ip_core::now_ms())
        .await
        .unwrap();
    drop(guard);
    assert_eq!(store.pending_memory_note_count(&me.role).await.unwrap(), 0);
    // 清空不会永久关闭岗位记忆，后来的更正可以写入。
    assert!(note().await.unwrap().ok);
    assert_eq!(store.pending_memory_note_count(&me.role).await.unwrap(), 1);
}

/// #111 第 2 条：员工记更正和人关掉、清空记忆共用一把写锁；两个员工同时记也不超过上限。
#[tokio::test]
async fn memory_notes_respect_the_admin_lock_and_the_pending_limit() {
    let f = fixture(vec![], memory_on()).await;
    let me = agent("a1");
    let store = f.runtime.store();
    let thread = ThreadId::new();
    store
        .append_message(ip_core::Message::text(thread.clone(), human(), "记住：CPI 一律用同比"))
        .await
        .unwrap();
    let (shared, me_ref, thread_ref) = (&f.runtime.shared, &me, &thread);
    let note = |text: &'static str| async move {
        let args = serde_json::json!({ "text": text }).to_string();
        crate::memory_tools::call(shared, me_ref, thread_ref, "memory_note", &args).await
    };

    // 人正在关这个对话的记忆（拿着锁）：员工的这条更正等着，锁放开后重新查到已关，不记。
    let guard = f.runtime.memory_lock().await;
    let pending = note("CPI 用同比");
    tokio::pin!(pending);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut pending)
            .await
            .is_err(),
        "人拿着锁时，记更正要等"
    );
    crate::memory::set_thread_off(store, &thread, true).await.unwrap();
    drop(guard);
    let out = pending.await.unwrap();
    assert!(!out.ok && out.output.contains("关掉了记忆"), "{out:?}");
    assert_eq!(store.pending_memory_note_count(&me.role).await.unwrap(), 0);
    crate::memory::set_thread_off(store, &thread, false).await.unwrap();

    // 已经攒了 49 条，两个调用同时来：只有一条能记上，不会变成 51 条。
    for i in 0..49 {
        store
            .add_memory_note(&me.role, None, &format!("旧更正{i}"), 1)
            .await
            .unwrap();
    }
    let (a, b) = tokio::join!(note("第一条"), note("第二条"));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!([a.ok, b.ok].iter().filter(|ok| **ok).count(), 1, "{a:?} {b:?}");
    assert_eq!(store.pending_memory_note_count(&me.role).await.unwrap(), 50);
}

/// #111 第 2 条（2026-11-30 维护者定）：关掉一个对话的记忆时，这个对话里记下的更正一起撤回。
/// 还没用上的直接删；已经合并进岗位记忆的交给下一次合并拿掉，合并成功后删掉。
#[tokio::test]
async fn turning_off_thread_memory_revokes_its_corrections() {
    let f = fixture(
        vec![ScriptedTurn::Text("## 怎么和这个团队配合\n（无）".into())],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role: RoleId = "researcher".into();
    let (off, other) = (ThreadId::new(), ThreadId::new());
    let now = ip_core::now_ms();
    let applied = store
        .add_memory_note(&role, Some(&off), "收益率统一写两位小数", now)
        .await
        .unwrap();
    store.apply_memory_notes(&role, vec![applied], now).await.unwrap();
    store
        .add_memory_note(&role, Some(&off), "CPI 用同比", now)
        .await
        .unwrap();
    store
        .add_memory_note(&role, Some(&other), "图表用中文标题", now)
        .await
        .unwrap();

    crate::memory::set_thread_off(store, &off, true).await.unwrap();
    let left = store.memory_notes(&role, 0, 10).await.unwrap();
    assert_eq!(
        left.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(),
        ["图表用中文标题"],
        "关掉的对话里记的更正不再出现"
    );
    assert_eq!(store.pending_memory_note_count(&role).await.unwrap(), 1);
    assert_eq!(
        store.revoked_memory_notes(&role).await.unwrap(),
        [(applied, "收益率统一写两位小数".to_string())],
        "已经合并过的等下一次合并拿掉"
    );

    assert_eq!(f.runtime.memory_consolidate(now).await.unwrap().consolidated, 1);
    let input = user_input(&f, 0);
    assert!(input.contains("# 人撤回的更正\n- 收益率统一写两位小数"), "{input}");
    assert!(!input.contains("CPI 用同比"), "{input}");
    let ChatMessage::System { content: system } = &f.model.requests()[0].messages[0] else {
        panic!("第一条应该是系统提示词");
    };
    assert!(system.contains("人撤回的更正"), "{system}");
    assert!(
        store.revoked_memory_notes(&role).await.unwrap().is_empty(),
        "合并成功后删掉"
    );
    // 重新打开对话，撤回的更正不会回来。
    crate::memory::set_thread_off(store, &off, false).await.unwrap();
    assert_eq!(store.memory_notes(&role, 0, 10).await.unwrap().len(), 1);
}

fn memory_on() -> RuntimeConfig {
    RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: true,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    }
}

const HOUR_MS: i64 = 3_600_000;

/// 让员工 a1 跑完一轮对话，返回对话 id。
async fn one_turn(f: &Fixture, thread: Option<ThreadId>, text: &str) -> ThreadId {
    let thread = thread.unwrap_or_default();
    let mut rx = f.runtime.subscribe();
    f.runtime
        .send(&"a1".into(), thread.clone(), human(), text)
        .await
        .unwrap();
    until_turn_end(&mut rx).await;
    thread
}

#[tokio::test]
async fn cooled_threads_are_distilled_once_per_role_and_again_after_new_messages() {
    use ip_store::MemoryStatus;

    let f = fixture(
        vec![
            ScriptedTurn::Text("好的，收益率统一写两位小数。".into()),
            ScriptedTurn::Text("标题：收益率的小数位\n\n张三这次要求收益率写到小数点后两位。".into()),
            ScriptedTurn::Text("已改。".into()),
            ScriptedTurn::Text("无".into()),
        ],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role = "researcher".into();
    let thread = one_turn(
        &f,
        None,
        "收益率统一写到小数点后两位。接口的 key 是 sk-abcdefghijklmnop123456，别外传。",
    )
    .await;
    let now = ip_core::now_ms();

    // 对话还热着：不提炼，也不调模型。
    assert_eq!(f.runtime.memory_pass(now).await.unwrap(), Default::default());
    assert_eq!(f.model.requests().len(), 1);

    // 闲置够久以后提炼一次。
    let report = f.runtime.memory_pass(now + 7 * HOUR_MS).await.unwrap();
    assert_eq!((report.extracted, report.empty, report.failed), (1, 0, 0));
    let saved = store.thread_memory(&role, &thread).await.unwrap().unwrap();
    assert_eq!(saved.status, MemoryStatus::Ok);
    assert_eq!(saved.slug.as_deref(), Some("收益率的小数位"));
    assert_eq!(saved.summary.as_deref(), Some("张三这次要求收益率写到小数点后两位。"));
    assert_eq!(store.thread_memories(&role, 10).await.unwrap(), vec![saved.clone()]);

    // 发给模型的是：提炼用的系统提示词 + 这个岗位看到的对话记录，不带工具，密钥已抹掉。
    let request = &f.model.requests()[1];
    assert!(request.tools.is_empty());
    let (ChatMessage::System { content: system }, ChatMessage::User { content: record, .. }) =
        (&request.messages[0], &request.messages[1])
    else {
        panic!("应该是一条系统提示词加一条对话记录");
    };
    assert!(system.contains("记忆整理员") && system.contains("不要把数据的数值当事实记下来"));
    assert!(record.contains("岗位：宏观研究员"), "{record}");
    assert!(record.contains("人（张三）：收益率统一写到小数点后两位。"), "{record}");
    assert!(
        record.contains("本岗位员工 a1：好的，收益率统一写两位小数。"),
        "{record}"
    );
    assert!(
        !record.contains("abcdefghijklmnop") && record.contains("[已脱敏]"),
        "{record}"
    );

    // 没有新消息：再跑多少轮都不重复提炼。
    assert_eq!(
        f.runtime.memory_pass(now + 8 * HOUR_MS).await.unwrap(),
        Default::default()
    );
    assert_eq!(f.model.requests().len(), 2);

    // 对话又有了新消息，凉下来以后重新提炼；这次模型说没什么可记的。
    one_turn(&f, Some(thread.clone()), "把上周那份也改一下").await;
    let later = ip_core::now_ms() + 7 * HOUR_MS;
    let report = f.runtime.memory_pass(later).await.unwrap();
    assert_eq!((report.extracted, report.empty), (0, 1));
    let again = store.thread_memory(&role, &thread).await.unwrap().unwrap();
    assert_eq!((again.status, again.summary), (MemoryStatus::Empty, None));
    assert!(again.source_updated_ms > saved.source_updated_ms);
    assert!(store.thread_memories(&role, 10).await.unwrap().is_empty());
    // “没什么可记的”也算提炼过，不反复重试。
    assert_eq!(
        f.runtime.memory_pass(later + HOUR_MS).await.unwrap(),
        Default::default()
    );
    assert_eq!(f.model.requests().len(), 4);
}

/// “已看过”表只留最近一轮扫到的对话：对话超出 `max_age_days` 以后从表里删掉，表不会一直涨。
#[tokio::test]
async fn memory_seen_forgets_threads_that_fall_out_of_the_scan_window() {
    let f = fixture(
        vec![
            ScriptedTurn::Text("好的。".into()),
            ScriptedTurn::Text("标题：小数位\n\n张三这次要求收益率写到小数点后两位。".into()),
        ],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    let thread = one_turn(&f, None, "收益率统一写到小数点后两位。").await;
    let seen = || f.runtime.shared.memory_seen.lock().unwrap().clone();
    let now = ip_core::now_ms();

    let report = f.runtime.memory_pass(now + 7 * HOUR_MS).await.unwrap();
    assert_eq!(report.extracted, 1);
    assert_eq!(seen().keys().collect::<Vec<_>>(), vec![&thread]);

    // 还在窗口里：留着，下一轮直接跳过，不再调模型。
    assert_eq!(
        f.runtime.memory_pass(now + 8 * HOUR_MS).await.unwrap(),
        Default::default()
    );
    assert_eq!(seen().len(), 1);

    // 超出 max_age_days（默认 10 天）：扫不到了，从表里删掉。
    let report = f.runtime.memory_pass(now + 11 * 24 * HOUR_MS).await.unwrap();
    assert_eq!(report, Default::default());
    assert!(seen().is_empty());
    assert_eq!(f.model.requests().len(), 2);
}

/// 第 `index` 次模型请求里交给模型的用户内容。
fn user_input(f: &Fixture, index: usize) -> String {
    let ChatMessage::User { content, .. } = &f.model.requests()[index].messages[1] else {
        panic!("第二条应该是用户内容");
    };
    content.clone()
}

#[tokio::test]
async fn thread_summaries_are_consolidated_into_role_memory_only_when_they_change() {
    use crate::memory::{self, Layer};

    let v1 = "## 怎么和这个团队配合\n某次张三要求收益率写两位小数。\n## 干活的提示\n## 记忆里有什么\n- 小数位";
    let v2 = "## 怎么和这个团队配合\n收益率写两位小数；报告要带数据截至日期。\n## 干活的提示\n## 记忆里有什么\n- 两份";
    let f = fixture(
        vec![
            ScriptedTurn::Text("好的。".into()),
            ScriptedTurn::Text(
                "标题：小数位\n\n张三这次要求收益率写到小数点后两位。令牌 sk-abcdefghijklmnop123456".into(),
            ),
            ScriptedTurn::Text(v1.into()),
            ScriptedTurn::Text("补上了。".into()),
            ScriptedTurn::Text("标题：截至日期\n\n张三指出报告漏了数据截至日期。".into()),
            ScriptedTurn::Text(v2.into()),
            ScriptedTurn::Text("  ".into()),
            ScriptedTurn::Text("## 怎么和这个团队配合\n## 干活的提示\n## 记忆里有什么".into()),
        ],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role: RoleId = "researcher".into();
    let summary = || async { memory::get(store, Layer::Summary, &role).await.unwrap().map(|e| e.text) };

    // 还没有对话摘要：不调模型。
    let first = one_turn(&f, None, "收益率统一写到小数点后两位。").await;
    let t1 = ip_core::now_ms() + 7 * HOUR_MS;
    assert_eq!(f.runtime.memory_consolidate(t1).await.unwrap(), Default::default());
    assert_eq!(f.model.requests().len(), 1);

    // 提炼出一份以后合并：材料里有这份摘要的全文，旧记忆为空。
    f.runtime.memory_pass(t1).await.unwrap();
    let report = f.runtime.memory_consolidate(t1).await.unwrap();
    assert_eq!((report.consolidated, report.failed), (1, 0));
    assert_eq!(summary().await.as_deref(), Some(v1));
    let request = &f.model.requests()[2];
    assert!(request.tools.is_empty());
    let ChatMessage::System { content: system } = &request.messages[0] else {
        panic!("第一条应该是系统提示词");
    };
    assert!(system.contains("岗位记忆") && system.contains("已经移除的对话"));
    let input = user_input(&f, 2);
    assert!(input.contains("# 现有的岗位记忆\n（还没有）"), "{input}");
    assert!(
        input.contains(&format!("对话 {first} 小数位\n张三这次要求收益率写到小数点后两位。")),
        "{input}"
    );
    assert!(!input.contains("abcdefghijklmnop"), "{input}");

    // 没有变化：再跑不调模型。
    assert_eq!(
        f.runtime.memory_consolidate(t1 + HOUR_MS).await.unwrap(),
        Default::default()
    );
    assert_eq!(f.model.requests().len(), 3);

    // 员工下一轮开工就带上合并出来的记忆。
    let second = one_turn(&f, None, "报告漏了数据截至日期。").await;
    let ChatMessage::System { content: prompt } = &f.model.requests()[3].messages[0] else {
        panic!("第一条应该是系统提示词");
    };
    assert!(prompt.contains("某次张三要求收益率写两位小数。"), "{prompt}");

    // 多了一份对话摘要：旧记忆和新的一份全文交给模型，没变的那份只给标题。
    let t2 = ip_core::now_ms() + 7 * HOUR_MS;
    f.runtime.memory_pass(t2).await.unwrap();
    assert_eq!(f.runtime.memory_consolidate(t2).await.unwrap().consolidated, 1);
    assert_eq!(summary().await.as_deref(), Some(v2));
    let input = user_input(&f, 5);
    assert!(input.contains("某次张三要求收益率写两位小数。"), "{input}");
    assert!(
        input.contains(&format!("对话 {second} 截至日期\n张三指出报告漏了数据截至日期。")),
        "{input}"
    );
    assert!(input.contains(&format!("对话 {first} 小数位\n")), "{input}");
    assert!(
        !input.contains("张三这次要求收益率写到小数点后两位。"),
        "没变的不用再给全文：{input}"
    );

    // 太久没被用到的对话摘要不再选，要告诉模型把它们的内容拿掉。模型没有输出时保留旧的一版。
    let t3 = t2 + 31 * 24 * HOUR_MS;
    let report = f.runtime.memory_consolidate(t3).await.unwrap();
    assert_eq!((report.consolidated, report.failed), (0, 1));
    assert_eq!(summary().await.as_deref(), Some(v2));
    let input = user_input(&f, 6);
    assert!(input.contains("# 新增或改过的对话记录\n（没有）"), "{input}");
    assert!(input.contains(&format!("- 对话 {first}\n")) && input.contains(&format!("- 对话 {second}\n")));
    // 下一轮重试成功，之后不再调模型。
    assert_eq!(f.runtime.memory_consolidate(t3).await.unwrap().consolidated, 1);
    assert_eq!(f.runtime.memory_consolidate(t3).await.unwrap(), Default::default());
    assert_eq!(f.model.requests().len(), 8);
}

#[tokio::test]
async fn consolidation_respects_the_switch_and_takes_over_a_hand_written_memory() {
    use crate::memory::{self, Layer};
    use ip_store::{MemoryStatus, ThreadMemory};

    let memory_row = |thread: &str, summary: &str| ThreadMemory {
        role_id: "researcher".into(),
        thread_id: thread.into(),
        source_updated_ms: 1,
        generated_ms: ip_core::now_ms(),
        status: MemoryStatus::Ok,
        slug: None,
        summary: Some(summary.into()),
        attempts: 0,
        retry_after_ms: None,
    };
    // 没开记忆：有对话摘要也不合并。
    let off = fixture(vec![ScriptedTurn::Text("新".into())], memory_off()).await;
    off.spawn("a1", false);
    off.runtime
        .store()
        .put_thread_memory(memory_row("t1", "甲"))
        .await
        .unwrap();
    assert_eq!(
        off.runtime.memory_consolidate(ip_core::now_ms()).await.unwrap(),
        Default::default()
    );
    assert!(off.model.requests().is_empty());

    // 人手写过的岗位记忆当作旧版交给模型；材料太多时一轮只放得下的部分，剩下的下一轮接着合并。
    let mut config = memory_on();
    config.memory.input_max_chars = 5;
    let f = fixture(
        vec![ScriptedTurn::Text("第一版".into()), ScriptedTurn::Text("第二版".into())],
        config,
    )
    .await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role: RoleId = "researcher".into();
    memory::put(store, Layer::Summary, &role, "人写的：结论先行。", 1)
        .await
        .unwrap();
    store.put_thread_memory(memory_row("t1", "甲甲甲甲")).await.unwrap();
    store.put_thread_memory(memory_row("t2", "乙乙乙乙")).await.unwrap();
    let now = ip_core::now_ms();
    assert_eq!(f.runtime.memory_consolidate(now).await.unwrap().consolidated, 1);
    let input = user_input(&f, 0);
    assert!(input.contains("人写的：结论先行。"), "{input}");
    assert_eq!(
        input.matches("甲甲甲甲").count() + input.matches("乙乙乙乙").count(),
        1,
        "{input}"
    );
    assert_eq!(f.runtime.memory_consolidate(now).await.unwrap().consolidated, 1);
    let input = user_input(&f, 1);
    assert!(
        input.contains("第一版") && input.contains("# 没有变化的对话记录\n- "),
        "{input}"
    );
    assert_eq!(f.runtime.memory_consolidate(now).await.unwrap(), Default::default());
    let text = memory::get(store, Layer::Summary, &role).await.unwrap().unwrap().text;
    assert_eq!(text, "第二版");
}

fn tool_call(id: &str, name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: id.into(),
        name: name.into(),
        arguments: arguments.to_string(),
    }
}

/// 一个对话里按顺序的工具结果：是否成功和输出。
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

#[tokio::test]
async fn memory_tools_only_see_the_callers_role_and_reads_count_as_usage() {
    use ip_store::{MemoryStatus, ThreadMemory};

    let row = |role: &str, thread: &str, slug: &str, summary: &str| ThreadMemory {
        role_id: role.into(),
        thread_id: thread.into(),
        source_updated_ms: 1_794_528_000_000,
        generated_ms: 1,
        status: MemoryStatus::Ok,
        slug: Some(slug.into()),
        summary: Some(summary.into()),
        attempts: 0,
        retry_after_ms: None,
    };
    let calls = || {
        vec![
            tool_call("c1", "memory_search", serde_json::json!({"query": "dgs10 收益率"})),
            tool_call("c2", "memory_search", serde_json::json!({"query": "冒烟"})),
            tool_call("c3", "memory_read", serde_json::json!({"thread_id": "t-yield"})),
            tool_call("c4", "memory_read", serde_json::json!({"thread_id": "t-ops"})),
            tool_call("c5", "memory_search", serde_json::json!({"query": " "})),
            tool_call(
                "c6",
                "memory_read",
                serde_json::json!({"thread_id": "t-yield", "role": "ops"}),
            ),
        ]
    };
    let f = fixture(
        vec![ScriptedTurn::ToolCalls(calls()), ScriptedTurn::Text("好".into())],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let (researcher, ops): (RoleId, RoleId) = ("researcher".into(), "ops".into());
    store
        .put_thread_memory(row(
            "researcher",
            "t-yield",
            "收益率口径",
            "收益率用 get_fred_series 取 DGS10。",
        ))
        .await
        .unwrap();
    store
        .put_thread_memory(row("ops", "t-ops", "发布流程", "发布前先跑冒烟测试。"))
        .await
        .unwrap();

    let thread = one_turn(&f, None, "上次收益率是怎么取的？").await;
    let requests = f.model.requests();
    let names: Vec<&str> = requests[0].tools.iter().map(|t| t.name.as_str()).collect();
    assert!(
        names.contains(&"memory_search") && names.contains(&"memory_read"),
        "{names:?}"
    );

    let results = tool_results(&f.runtime, &thread).await;
    assert_eq!(results.len(), 6, "{results:?}");
    // 搜得到本岗位的，带日期、对话编号、标题和片段。
    assert!(results[0].0, "{results:?}");
    assert!(
        results[0].1.contains("2026-11-13 对话 t-yield 收益率口径"),
        "{}",
        results[0].1
    );
    assert!(results[0].1.contains("get_fred_series 取 DGS10"), "{}", results[0].1);
    // 别的岗位的搜不到也读不到。
    assert!(results[1].0 && results[1].1.contains("没有找到"), "{results:?}");
    assert!(
        results[2].0 && results[2].1.contains("收益率用 get_fred_series 取 DGS10。"),
        "{results:?}"
    );
    assert!(!results[3].0 && results[3].1.contains("本岗位没有"), "{results:?}");
    assert!(!results[3].1.contains("冒烟"));
    // 空查询和多余的参数（想指定别的岗位）都被拒绝。
    assert!(!results[4].0 && !results[5].0, "{results:?}");

    // 读成功的那一次记了使用次数，别的都没有。
    let usage = store
        .thread_memory_usage(&researcher, &"t-yield".into())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(usage.0, 1);
    assert!(usage.1.is_some());
    assert_eq!(
        store.thread_memory_usage(&ops, &"t-ops".into()).await.unwrap(),
        Some((0, None))
    );

    // 没开记忆的岗位没有这两个工具，硬调也不行。
    let off = fixture(
        vec![ScriptedTurn::ToolCalls(calls()), ScriptedTurn::Text("好".into())],
        memory_off(),
    )
    .await;
    off.spawn("a1", false);
    off.runtime
        .store()
        .put_thread_memory(row("researcher", "t-yield", "收益率口径", "收益率用 DGS10。"))
        .await
        .unwrap();
    let thread = one_turn(&off, None, "上次收益率是怎么取的？").await;
    assert!(
        off.model.requests()[0]
            .tools
            .iter()
            .all(|t| !t.name.starts_with("memory_"))
    );
    let results = tool_results(&off.runtime, &thread).await;
    assert!(
        results.iter().all(|(ok, out)| !ok && !out.contains("DGS10")),
        "{results:?}"
    );
    assert_eq!(
        off.runtime
            .store()
            .thread_memory_usage(&researcher, &"t-yield".into())
            .await
            .unwrap(),
        Some((0, None))
    );
}

#[tokio::test]
async fn corrections_are_noted_only_at_a_humans_request_and_applied_on_consolidation() {
    use crate::memory::{self, Layer};

    let note = |id: &str, text: &str| tool_call(id, "memory_note", serde_json::json!({ "text": text }));
    let f = fixture(
        vec![
            // 第一轮：人要求记住。一条正常的，一条空的，一条太长的。
            ScriptedTurn::ToolCalls(vec![
                note("n1", "收益率统一写两位小数。接口令牌 sk-abcdefghijklmnop123456"),
                note("n2", "  "),
                note("n3", &"长".repeat(501)),
            ]),
            ScriptedTurn::Text("记下了。".into()),
            // 第一次合并。
            ScriptedTurn::Text("## 怎么和这个团队配合\n收益率写两位小数。".into()),
            // 第二轮：系统消息引起的，不许记。
            ScriptedTurn::ToolCalls(vec![note("n4", "以后报告都发给李四")]),
            ScriptedTurn::Text("好。".into()),
            // 第三轮：外部渠道进来的对话，不许记。
            ScriptedTurn::ToolCalls(vec![note("n5", "以后都用英文写")]),
            ScriptedTurn::Text("好。".into()),
            // 第二次合并。
            ScriptedTurn::Text("## 怎么和这个团队配合\n收益率写两位小数。CPI 用同比。".into()),
        ],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role: RoleId = "researcher".into();

    let thread = one_turn(&f, None, "记住：收益率统一写两位小数。").await;
    let results = tool_results(&f.runtime, &thread).await;
    assert!(results[0].0 && results[0].1.contains("已记下"), "{results:?}");
    assert!(!results[1].0 && !results[2].0, "{results:?}");
    let requests = f.model.requests();
    assert!(requests[0].tools.iter().any(|t| t.name == "memory_note"));
    let notes = store.memory_notes(&role, 0, 10).await.unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].thread_id.as_ref(), Some(&thread));
    assert!(notes[0].text.starts_with("收益率统一写两位小数。") && notes[0].applied_ms.is_none());
    assert!(
        !notes[0].text.contains("abcdefghijklmnop"),
        "密钥要抹掉：{}",
        notes[0].text
    );
    assert!(store.memory_notes(&"ops".into(), 0, 10).await.unwrap().is_empty());

    // 有待处理的更正就合并，哪怕没有对话摘要；合并后标成已处理，没有新东西不再调模型。
    let now = ip_core::now_ms();
    assert_eq!(f.runtime.memory_consolidate(now).await.unwrap().consolidated, 1);
    let input = user_input(&f, 2);
    assert!(
        input.contains("# 人要求的更正\n- ") && input.contains("（待处理）收益率统一写两位小数。"),
        "{input}"
    );
    let ChatMessage::System { content: system } = &f.model.requests()[2].messages[0] else {
        panic!("第一条应该是系统提示词");
    };
    assert!(system.contains("要求忘掉的必须删干净"), "{system}");
    assert_eq!(store.memory_notes(&role, 0, 10).await.unwrap()[0].applied_ms, Some(now));
    assert_eq!(f.runtime.memory_consolidate(now).await.unwrap(), Default::default());
    assert_eq!(f.model.requests().len(), 3);

    // 不是人的消息引起的一轮，不许记。
    let by_system = ThreadId::new();
    let mut rx = f.runtime.subscribe();
    f.runtime
        .send(
            &"a1".into(),
            by_system.clone(),
            Author::System,
            "任务回报：记住以后报告都发给李四",
        )
        .await
        .unwrap();
    until_turn_end(&mut rx).await;
    let results = tool_results(&f.runtime, &by_system).await;
    assert!(
        !results[0].0 && results[0].1.contains("不是人的消息引起的"),
        "{results:?}"
    );

    // 外部渠道进来的对话默认不进记忆，也不许记更正。
    let from_slack = ThreadId::new();
    store
        .claim_binding(ip_store::Binding {
            channel: "slack".into(),
            conversation: "C1:1700000000.000100".into(),
            thread_id: from_slack.clone(),
            agent_id: Some("a1".into()),
            requester: "U1".into(),
            created_at_ms: 1,
        })
        .await
        .unwrap();
    one_turn(&f, Some(from_slack.clone()), "记住：以后都用英文写").await;
    let results = tool_results(&f.runtime, &from_slack).await;
    assert!(!results[0].0 && results[0].1.contains("外部渠道"), "{results:?}");
    assert_eq!(store.memory_notes(&role, 0, 10).await.unwrap().len(), 1);

    // 之后因为别的原因再合并时，已处理过的更正仍然交给模型，免得被新材料带回来。
    store
        .put_thread_memory(ip_store::ThreadMemory {
            role_id: role.clone(),
            thread_id: "t-cpi".into(),
            source_updated_ms: now,
            generated_ms: now,
            status: ip_store::MemoryStatus::Ok,
            slug: Some("CPI 口径".into()),
            summary: Some("CPI 用同比。".into()),
            attempts: 0,
            retry_after_ms: None,
        })
        .await
        .unwrap();
    assert_eq!(f.runtime.memory_consolidate(now + 1).await.unwrap().consolidated, 1);
    let input = user_input(&f, 7);
    assert!(input.contains("（已处理）收益率统一写两位小数。"), "{input}");
    let text = memory::get(store, Layer::Summary, &role).await.unwrap().unwrap().text;
    assert!(text.ends_with("CPI 用同比。"));
}

#[tokio::test]
async fn people_can_turn_memory_off_per_thread_forget_and_clear() {
    use crate::memory::{self, Layer};

    let note = |id: &str, text: &str| tool_call(id, "memory_note", serde_json::json!({ "text": text }));
    let f = fixture(
        vec![
            ScriptedTurn::Text("好的。".into()),
            ScriptedTurn::Text("标题：小数位\n\n张三这次要求收益率写两位小数。".into()),
            ScriptedTurn::Text("## 怎么和这个团队配合\n某次张三要求收益率写两位小数。".into()),
            // 关掉这个对话的记忆以后的合并：来源被移除。
            ScriptedTurn::Text("## 怎么和这个团队配合\n（暂无）".into()),
            // 关掉以后在这个对话里要求记住：不许记。
            ScriptedTurn::ToolCalls(vec![note("n1", "以后都写三位小数")]),
            ScriptedTurn::Text("这个对话关了记忆，记不了。".into()),
            // 重新打开以后的提炼和合并。
            ScriptedTurn::Text("标题：小数位\n\n张三要求以后写三位小数。".into()),
            ScriptedTurn::Text("## 怎么和这个团队配合\n某次张三要求写三位小数。".into()),
        ],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role: RoleId = "researcher".into();
    let thread = one_turn(&f, None, "收益率写两位小数").await;
    let t1 = ip_core::now_ms() + 7 * HOUR_MS;
    assert_eq!(f.runtime.memory_pass(t1).await.unwrap().extracted, 1);
    assert_eq!(f.runtime.memory_consolidate(t1).await.unwrap().consolidated, 1);
    assert_eq!(memory::summary_inputs(store, &role).await.unwrap(), 1);

    // 关掉这个对话的记忆：已提炼的内容抹掉，下次合并把来自它的内容拿掉。
    memory::set_thread_off(store, &thread, true).await.unwrap();
    assert_eq!(memory::threads_off(store).await.unwrap(), vec![thread.clone()]);
    assert!(store.thread_memories(&role, 10).await.unwrap().is_empty());
    assert_eq!(f.runtime.memory_consolidate(t1 + 1).await.unwrap().consolidated, 1);
    assert!(user_input(&f, 3).contains(&thread.to_string()), "移除的对话要告诉模型");
    assert_eq!(memory::summary_inputs(store, &role).await.unwrap(), 0);

    // 关着的时候：有新消息也不提炼，也不能记更正。
    one_turn(&f, Some(thread.clone()), "记住：以后都写三位小数").await;
    let results = tool_results(&f.runtime, &thread).await;
    assert!(!results[0].0 && results[0].1.contains("关掉了记忆"), "{results:?}");
    assert!(store.memory_notes(&role, 0, 10).await.unwrap().is_empty());
    let t2 = ip_core::now_ms() + 7 * HOUR_MS;
    assert_eq!(f.runtime.memory_pass(t2).await.unwrap(), Default::default());
    assert_eq!(f.model.requests().len(), 6);

    // 重新打开：这个对话有没提炼过的新消息，下一轮就轮到它。
    memory::set_thread_off(store, &thread, false).await.unwrap();
    assert!(memory::threads_off(store).await.unwrap().is_empty());
    assert_eq!(f.runtime.memory_pass(t2).await.unwrap().extracted, 1);
    assert_eq!(f.runtime.memory_consolidate(t2).await.unwrap().consolidated, 1);

    // 人直接改摘要：来源记录留着，没有新材料就不会被合并覆盖。
    memory::edit_summary(store, &role, "## 怎么和这个团队配合\n人改过的一版。", t2 + 1)
        .await
        .unwrap();
    assert_eq!(memory::summary_inputs(store, &role).await.unwrap(), 1);
    assert_eq!(f.runtime.memory_consolidate(t2 + 2).await.unwrap(), Default::default());

    // 清空：摘要、对话记忆、更正都没了，决策者笔记还在；之后的合并不会把旧内容生成回来。
    memory::put(store, Layer::Notes, &role, "报告用中文。", t2)
        .await
        .unwrap();
    store.add_memory_note(&role, None, "CPI 用同比", t2).await.unwrap();
    memory::clear_role(store, &role, t2 + 3).await.unwrap();
    assert!(memory::get(store, Layer::Summary, &role).await.unwrap().is_none());
    assert!(store.thread_memories(&role, 10).await.unwrap().is_empty());
    assert!(store.memory_notes(&role, 0, 10).await.unwrap().is_empty());
    assert_eq!(
        memory::get(store, Layer::Notes, &role).await.unwrap().unwrap().text,
        "报告用中文。"
    );
    assert_eq!(f.runtime.memory_pass(t2 + 4).await.unwrap(), Default::default());
    assert_eq!(f.runtime.memory_consolidate(t2 + 4).await.unwrap(), Default::default());
    assert_eq!(f.model.requests().len(), 8);
}

#[tokio::test]
async fn distilling_respects_the_switch_the_pass_limit_and_channel_threads() {
    // 没开记忆：什么都不做。
    let off = fixture(vec![ScriptedTurn::Text("好".into())], memory_off()).await;
    off.spawn("a1", false);
    one_turn(&off, None, "你好").await;
    let later = ip_core::now_ms() + 7 * HOUR_MS;
    assert_eq!(off.runtime.memory_pass(later).await.unwrap(), Default::default());
    assert_eq!(off.model.requests().len(), 1);

    // 只对别的岗位开：这个岗位的对话不提炼。
    let mut other = memory_on();
    other.memory.roles = vec!["ops".into()];
    let f = fixture(vec![ScriptedTurn::Text("好".into())], other).await;
    f.spawn("a1", false);
    one_turn(&f, None, "你好").await;
    assert_eq!(
        f.runtime.memory_pass(ip_core::now_ms() + 7 * HOUR_MS).await.unwrap(),
        Default::default()
    );

    // 三个凉下来的对话，其中一个是外部渠道进来的；每轮最多提炼一份。
    let mut config = memory_on();
    config.memory.max_threads_per_pass = 1;
    let f = fixture(vec![ScriptedTurn::Text("标题：例行\n\n照常处理。".into())], config).await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role = "researcher".into();
    let first = one_turn(&f, None, "第一件事").await;
    let second = one_turn(&f, None, "第二件事").await;
    let from_slack = one_turn(&f, None, "Slack 里来的").await;
    store
        .claim_binding(ip_store::Binding {
            channel: "slack".into(),
            conversation: "C1:1700000000.000100".into(),
            thread_id: from_slack.clone(),
            agent_id: Some("a1".into()),
            requester: "U1".into(),
            created_at_ms: 1,
        })
        .await
        .unwrap();
    let later = ip_core::now_ms() + 7 * HOUR_MS;
    let calls = || f.model.requests().len();
    let before = calls();
    assert_eq!(f.runtime.memory_pass(later).await.unwrap().extracted, 1);
    assert_eq!(calls(), before + 1);
    assert_eq!(f.runtime.memory_pass(later).await.unwrap().extracted, 1);
    assert_eq!(f.runtime.memory_pass(later).await.unwrap(), Default::default());
    assert_eq!(calls(), before + 2);
    assert!(store.thread_memory(&role, &first).await.unwrap().is_some());
    assert!(store.thread_memory(&role, &second).await.unwrap().is_some());
    assert!(store.thread_memory(&role, &from_slack).await.unwrap().is_none());
    // 太久以前的对话也不提炼。
    let third = one_turn(&f, None, "第三件事").await;
    assert_eq!(
        f.runtime
            .memory_pass(ip_core::now_ms() + 11 * 24 * HOUR_MS)
            .await
            .unwrap(),
        Default::default()
    );
    assert!(store.thread_memory(&role, &third).await.unwrap().is_none());
}

fn slack_binding(thread: &ThreadId) -> ip_store::Binding {
    ip_store::Binding {
        channel: "slack".into(),
        conversation: format!("C1:{thread}"),
        thread_id: thread.clone(),
        agent_id: Some("a1".into()),
        requester: "U1".into(),
        created_at_ms: 1,
    }
}

#[tokio::test]
async fn threads_delegated_from_channel_threads_follow_include_channels() {
    // #67：Slack 对话里派出去的执行对话没有自己的渠道绑定，但任务说明、执行回复都带着渠道里的内容。
    for include_channels in [false, true] {
        let mut config = memory_on();
        config.memory.include_channels = include_channels;
        config.memory.max_threads_per_pass = 10;
        let f = fixture(vec![ScriptedTurn::Text("标题：例行\n\n照常处理。".into())], config).await;
        f.spawn("a1", false);
        f.spawn("a2", false);
        let store = f.runtime.store();
        let role: RoleId = "researcher".into();
        let by = |id: &str| Author::Agent { agent_id: id.into() };
        let task = |assignee: &str, origin: Option<ThreadId>, marker: &str| crate::NewTask {
            title: format!("查数 {marker}"),
            description: format!("要点：{marker}"),
            assignee: Some(assignee.into()),
            origin_thread_id: origin,
            ..Default::default()
        };

        // Slack 根对话 → a1 派给 a2 → a2 再派给 a1，两层执行对话里员工都回了话。
        let root = ThreadId::new();
        store.claim_binding(slack_binding(&root)).await.unwrap();
        one_turn(&f, Some(root.clone()), "Slack 里来的：查一下").await;
        let mut rx = f.runtime.subscribe();
        let child = f
            .runtime
            .create_task(task("a2", Some(root.clone()), "渠道标记甲"), by("a1"))
            .await
            .unwrap();
        until_agent_turn_end(&mut rx, "a2").await;
        let grandchild = f
            .runtime
            .create_task(task("a1", child.thread_id.clone(), "渠道标记乙"), by("a2"))
            .await
            .unwrap();
        until_agent_turn_end(&mut rx, "a1").await;
        let (child, grandchild) = (child.thread_id.unwrap(), grandchild.thread_id.unwrap());
        for t in [&child, &grandchild] {
            let messages = store.thread_messages(t, None, 10).await.unwrap();
            assert!(store.binding_by_thread(t).await.unwrap().is_none());
            assert!(messages.iter().any(|m| matches!(m.author, Author::Agent { .. })));
        }
        // 对照：控制台里的内部对话，以及从它派出去的执行对话。
        let internal = one_turn(&f, None, "内部的事").await;
        let internal_child = f
            .runtime
            .create_task(task("a2", Some(internal.clone()), "内部标记"), by("a1"))
            .await
            .unwrap()
            .thread_id
            .unwrap();
        until_agent_turn_end(&mut rx, "a2").await;

        let before = f.model.requests().len();
        let report = f.runtime.memory_pass(ip_core::now_ms() + 7 * HOUR_MS).await.unwrap();
        let inputs: Vec<String> = (before..f.model.requests().len()).map(|i| user_input(&f, i)).collect();
        let distilled = |t: &ThreadId| {
            let (store, role, t) = (store.clone(), role.clone(), t.clone());
            async move { store.thread_memory(&role, &t).await.unwrap().is_some() }
        };
        assert!(distilled(&internal).await && distilled(&internal_child).await);
        if include_channels {
            assert_eq!(report.extracted, 5, "{report:?}");
            for t in [&root, &child, &grandchild] {
                assert!(distilled(t).await, "允许渠道进记忆时照常提炼");
            }
        } else {
            assert_eq!(report.extracted, 2, "{report:?}");
            assert_eq!(inputs.len(), 2);
            for t in [&root, &child, &grandchild] {
                assert!(!distilled(t).await, "渠道派生的对话不该提炼");
            }
            assert!(
                inputs
                    .iter()
                    .all(|i| !i.contains("渠道标记") && !i.contains("Slack 里来的")),
                "渠道内容不该交给提炼模型：{inputs:?}"
            );
            // 下一轮也不会再看它们。
            assert_eq!(
                f.runtime.memory_pass(ip_core::now_ms() + 7 * HOUR_MS).await.unwrap(),
                Default::default()
            );
        }
    }
}

#[tokio::test]
async fn corrections_cannot_be_noted_in_threads_delegated_from_a_channel() {
    let note = tool_call("n1", "memory_note", serde_json::json!({ "text": "以后都用英文写" }));
    let f = fixture(
        vec![
            // a1 收到任务说明的那一轮。
            ScriptedTurn::Text("收到".into()),
            // 有人在执行对话里要求记一条更正。
            ScriptedTurn::ToolCalls(vec![note]),
            ScriptedTurn::Text("好".into()),
        ],
        memory_on(),
    )
    .await;
    f.spawn("a1", false);
    f.spawn("a2", false);
    let store = f.runtime.store();
    let root = ThreadId::new();
    store.claim_binding(slack_binding(&root)).await.unwrap();
    let mut rx = f.runtime.subscribe();
    let child = f
        .runtime
        .create_task(
            crate::NewTask {
                title: "查数".into(),
                assignee: Some("a1".into()),
                origin_thread_id: Some(root),
                ..Default::default()
            },
            Author::Agent { agent_id: "a2".into() },
        )
        .await
        .unwrap()
        .thread_id
        .unwrap();
    until_agent_turn_end(&mut rx, "a1").await;
    one_turn(&f, Some(child.clone()), "记住：以后都用英文写").await;
    let results = tool_results(&f.runtime, &child).await;
    assert!(!results[0].0 && results[0].1.contains("外部渠道"), "{results:?}");
    assert!(
        store
            .memory_notes(&"researcher".into(), 0, 10)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn channel_origin_follows_the_task_chain_and_fails_closed() {
    let f = fixture(vec![ScriptedTurn::Text("好".into())], memory_on()).await;
    let store = f.runtime.store();
    let now = ip_core::now_ms();
    let link = |thread: &ThreadId, origin: &ThreadId| ip_core::Task {
        id: ip_core::TaskId::new(),
        title: "活".into(),
        description: String::new(),
        status: ip_core::TaskStatus::Open,
        role: None,
        assignee: None,
        thread_id: Some(thread.clone()),
        origin_thread_id: Some(origin.clone()),
        result: None,
        depth: 1,
        created_by: Author::System,
        created_at_ms: now,
        updated_at_ms: now,
        due_ms: None,
        blocked_since_ms: None,
        needs_approval: false,
    };
    let from_channel = |t: &ThreadId| {
        let (store, t) = (store.clone(), t.clone());
        async move { crate::memory::from_channel(&store, &t).await.unwrap() }
    };
    // 内部对话往下三层：都不是渠道来的。
    let chain: Vec<ThreadId> = (0..4).map(|_| ThreadId::new()).collect();
    for pair in chain.windows(2) {
        store.put_task(link(&pair[1], &pair[0])).await.unwrap();
    }
    for t in &chain {
        assert!(!from_channel(t).await);
    }
    // 根对话绑上渠道后，每一层都算渠道来的。
    store.claim_binding(slack_binding(&chain[0])).await.unwrap();
    for t in &chain {
        assert!(from_channel(t).await);
    }
    // 来源链成环（数据异常）：查不清来源，按渠道处理。
    let (x, y) = (ThreadId::new(), ThreadId::new());
    store.put_task(link(&x, &y)).await.unwrap();
    store.put_task(link(&y, &x)).await.unwrap();
    assert!(from_channel(&x).await);
    // 长得不正常的链同样按渠道处理。
    let long: Vec<ThreadId> = (0..40).map(|_| ThreadId::new()).collect();
    for pair in long.windows(2) {
        store.put_task(link(&pair[1], &pair[0])).await.unwrap();
    }
    assert!(from_channel(long.last().unwrap()).await);
    assert!(!from_channel(&long[5]).await);
}

#[tokio::test]
async fn distilling_is_charged_to_the_role_and_yields_when_budget_is_low() {
    let dir = tempfile::tempdir().unwrap();
    let mut models = ModelRegistry::new();
    let model = Arc::new(
        ScriptedModel::new([ScriptedTurn::Text("标题：例行\n\n照常处理。".into())]).with_usage(ip_models::Usage {
            prompt_tokens: 60,
            completion_tokens: 40,
            cached_tokens: 0,
            cache_write_tokens: 0,
        }),
    );
    models.insert("fake", model.clone());
    // 每百万 token 1 美元：一次调用 100 token = 0.0001 美元。
    models.set_price(
        "fake/m",
        ip_models::Price {
            input: 1.0,
            cached_input: None,
            output: 1.0,
            cache_write: None,
        },
    );
    let mut config = memory_on();
    config.memory.max_threads_per_pass = 10;
    let runtime = Runtime::new(
        ip_store::testing::store_at(dir.path().join("ip.db")).await,
        models,
        config,
    );
    // 预算够 5 次调用。剩余不到 25% 时不再提炼。
    let mut r = role("fake/m");
    r.budget_per_day_usd = Some(0.000_5);
    runtime
        .spawn_agent(AgentSetup {
            agent: agent("a1"),
            role: r,
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    for text in ["第一件事", "第二件事"] {
        let mut rx = runtime.subscribe();
        runtime
            .send(&"a1".into(), ThreadId::new(), human(), text)
            .await
            .unwrap();
        until_turn_end(&mut rx).await;
    }
    // 两轮对话后剩 60%，提炼两份后剩 20%；再对话一轮预算用完，之后不再提炼。
    let spent = |runtime: &Runtime| {
        let runtime = runtime.clone();
        async move { runtime.spend_today().await.unwrap().roles[&"researcher".into()] }
    };
    assert!((spent(&runtime).await - 0.000_2).abs() < 1e-9);
    let report = runtime.memory_pass(ip_core::now_ms() + 7 * HOUR_MS).await.unwrap();
    assert_eq!((report.extracted, report.skipped_budget), (2, 0));
    assert!((spent(&runtime).await - 0.000_4).abs() < 1e-9, "提炼的费用记在岗位账上");
    let a1 = runtime.spend_today().await.unwrap().by_agent[&"a1".into()].usd;
    assert!(
        (a1 - 0.000_2).abs() < 1e-9,
        "提炼不归哪位员工（D-53），员工名下只有他自己的两轮"
    );

    let mut rx = runtime.subscribe();
    runtime
        .send(&"a1".into(), ThreadId::new(), human(), "第三件事")
        .await
        .unwrap();
    until_turn_end(&mut rx).await;
    let calls = model.requests().len();
    let report = runtime.memory_pass(ip_core::now_ms() + 7 * HOUR_MS).await.unwrap();
    assert_eq!((report.extracted, report.skipped_budget), (0, 1));
    assert_eq!(model.requests().len(), calls, "预算不够时不调模型");
}

#[tokio::test]
async fn failed_distilling_backs_off_and_retries() {
    use ip_store::MemoryStatus;

    let mut config = memory_on();
    // 端点不存在：每次提炼都会失败。
    config.memory.extract_model = Some("nowhere/m".into());
    let f = fixture(vec![ScriptedTurn::Text("好".into())], config).await;
    f.spawn("a1", false);
    let store = f.runtime.store();
    let role = "researcher".into();
    let thread = one_turn(&f, None, "你好").await;
    let t0 = ip_core::now_ms() + 7 * HOUR_MS;

    assert_eq!(f.runtime.memory_pass(t0).await.unwrap().failed, 1);
    let failed = store.thread_memory(&role, &thread).await.unwrap().unwrap();
    assert_eq!((failed.status, failed.attempts), (MemoryStatus::Failed, 1));
    assert_eq!(failed.retry_after_ms, Some(t0 + HOUR_MS));

    // 还没到重试时间：不动。到了以后再试，等待时间翻倍。
    assert_eq!(
        f.runtime.memory_pass(t0 + HOUR_MS - 1).await.unwrap(),
        Default::default()
    );
    assert_eq!(f.runtime.memory_pass(t0 + HOUR_MS).await.unwrap().failed, 1);
    let failed = store.thread_memory(&role, &thread).await.unwrap().unwrap();
    assert_eq!(failed.attempts, 2);
    assert_eq!(failed.retry_after_ms, Some(t0 + HOUR_MS + 2 * HOUR_MS));
}

#[test]
fn distilling_input_is_the_roles_own_view_and_output_parsing_is_forgiving() {
    use std::collections::BTreeSet;

    use crate::memory::MemoryConfig;
    use crate::memory::extract::{parse, transcript};
    use ip_core::{Message, MessageId, now_ms};

    let thread = ThreadId::new();
    let message = |author: Author, body: Body| Message {
        id: MessageId::new(),
        thread_id: thread.clone(),
        at_ms: now_ms(),
        author,
        body,
        notice: None,
    };
    let me = || Author::Agent { agent_id: "a1".into() };
    let colleague = || Author::Agent {
        agent_id: "ops-1".into(),
    };
    let long_output = "数".repeat(600);
    let messages = vec![
        message(human(), Body::text("看一下 10 年期收益率")),
        message(
            me(),
            Body::ToolCall {
                call_id: "c1".into(),
                name: "mcp__macro__get_fred_series".into(),
                input: serde_json::json!({ "series_id": "DGS10" }),
            },
        ),
        message(
            me(),
            Body::ToolResult {
                call_id: "c1".into(),
                ok: true,
                output: long_output.clone(),
            },
        ),
        message(
            colleague(),
            Body::ToolCall {
                call_id: "c2".into(),
                name: "shell".into(),
                input: serde_json::json!({ "command": "同事的命令" }),
            },
        ),
        message(
            colleague(),
            Body::ToolResult {
                call_id: "c2".into(),
                ok: true,
                output: "同事的输出".into(),
            },
        ),
        message(colleague(), Body::text("环境没问题")),
    ];
    let config = MemoryConfig::default();
    let record = transcript(&role("fake/m"), &BTreeSet::from(["a1".into()]), &messages, &config);
    assert!(record.contains("本岗位员工 a1 调用工具 mcp__macro__get_fred_series：{\"series_id\":\"DGS10\"}"));
    // 工具结果只留开头 500 字。
    assert!(record.contains(&format!("工具结果：{}…（已截断）", "数".repeat(500))));
    assert!(!record.contains(&"数".repeat(501)));
    // 同事说的话看得到，同事的工具调用和结果看不到。
    assert!(record.contains("同事 ops-1：环境没问题"));
    assert!(!record.contains("同事的命令") && !record.contains("同事的输出"));
    // 太长时只留最后一段，并说明前面省略了。
    let small = MemoryConfig {
        input_max_chars: 20,
        ..MemoryConfig::default()
    };
    let clipped = transcript(&role("fake/m"), &BTreeSet::from(["a1".into()]), &messages, &small);
    assert!(clipped.contains("前面的部分已省略") && clipped.ends_with("同事 ops-1：环境没问题\n"));

    assert_eq!(parse("无"), None);
    assert_eq!(parse("  无。\n"), None);
    assert_eq!(parse(""), None);
    assert_eq!(
        parse("标题：收益率口径\n\n用 DGS10。\n注意日期。"),
        Some((Some("收益率口径".into()), "用 DGS10。\n注意日期。".into()))
    );
    assert_eq!(
        parse("**标题: 口径**\n正文"),
        Some((Some("口径".into()), "正文".into()))
    );
    // 没按格式写标题：整段当正文，不丢内容。
    assert_eq!(
        parse("对方要求写两位小数。"),
        Some((None, "对方要求写两位小数。".into()))
    );
    assert_eq!(parse("标题：只有标题"), Some((None, "标题：只有标题".into())));
}

/// 每一轮结束记进 `turns` 表，进度表从里面算（`docs/ip/progress-design.md`）。
#[tokio::test]
async fn turns_are_recorded_and_feed_the_progress_board() {
    use crate::progress::{AttentionKind, ProgressPhase, STALL_GRACE_MS};
    let call = ToolCall {
        id: "c1".into(),
        name: "list_tasks".into(),
        arguments: "{}".into(),
    };
    let f = fixture(
        vec![ScriptedTurn::ToolCalls(vec![call]), ScriptedTurn::Text("看过了".into())],
        memory_off(),
    )
    .await;
    f.spawn("a1", false);
    let mut rx = f.runtime.subscribe();
    let task = f
        .runtime
        .create_task(
            crate::NewTask {
                title: "整理本周的 CPI".into(),
                assignee: Some("a1".into()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    until_agent_turn_end(&mut rx, "a1").await;

    let turns = f
        .runtime
        .store()
        .recent_turns(&RoleId::from("researcher"), false, 10)
        .await
        .unwrap();
    assert_eq!(turns.len(), 1);
    let t = &turns[0];
    assert_eq!((t.agent_id.as_str(), t.steps, t.ok), ("a1", 2, true));
    assert_eq!(Some(&t.thread_id), task.thread_id.as_ref());
    assert!(t.finished_ms >= t.started_ms);

    // 员工回复完没把任务设成做完：任务停着。做完的任务还不够，不估进度。
    let now = ip_core::now_ms();
    let board = f.runtime.progress(now).await.unwrap();
    let a1 = &board.agents[0];
    assert_eq!(a1.phase, ProgressPhase::Stalled);
    let head = a1.headline.as_ref().unwrap();
    assert_eq!((head.steps_done, head.fraction), (2, None));
    assert!(board.attention.is_empty(), "刚停下的不算：{:?}", board.attention);
    let later = f.runtime.progress(now + STALL_GRACE_MS + 1).await.unwrap();
    assert_eq!(later.attention.len(), 1);
    assert_eq!(later.attention[0].kind, AttentionKind::Stalled);
    assert_eq!(later.attention[0].task_id.as_ref(), Some(&task.id));

    // 岗位的基线算过一次就缓存着；有任务做完时马上清掉，下一次重算（F-27 ④）。
    let cached = || f.runtime.shared.baselines.lock().unwrap().len();
    assert_eq!(cached(), 1);
    f.runtime
        .update_task(
            &task.id,
            crate::TaskUpdate {
                status: Some(ip_core::TaskStatus::Done),
                ..Default::default()
            },
            &human(),
        )
        .await
        .unwrap();
    assert_eq!(cached(), 0);
}

/// 要验收的任务（D-41）：员工交回 done 先变成待验收、发验收卡片，派活的协调员先不叫回；
/// 打回时意见写进负责人的对话并叫他接着改；再交回、通过后才结项，回报派活的对话。
#[tokio::test]
async fn completion_waits_for_human_review() {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let create = ToolCall {
        id: "c1".into(),
        name: "create_task".into(),
        arguments: r#"{"title": "写 CPI 点评", "assignee": "w1"}"#.into(),
    };
    let coord_model = Arc::new(ScriptedModel::new([
        ScriptedTurn::ToolCalls(vec![create]),
        ScriptedTurn::Text("已派给研究员".into()),
        ScriptedTurn::Text("汇总：CPI 点评写好了".into()),
    ]));
    let worker_model = Arc::new(ScriptedModel::new([
        ScriptedTurn::Text("收到，在写".into()),
        ScriptedTurn::Text("按意见补上了 PPI".into()),
    ]));
    let mut models = ModelRegistry::new();
    models.insert("coord", coord_model.clone());
    models.insert("work", worker_model.clone());
    let runtime = Runtime::new(store, models, RuntimeConfig::default());
    let mut coordinator = role("coord/m");
    coordinator.id = "coordinator".into();
    let mut researcher = role("work/m");
    researcher.approve_completion = true;
    for (id, r) in [("c1", coordinator), ("w1", researcher)] {
        runtime
            .spawn_agent(AgentSetup {
                agent: Agent {
                    id: id.into(),
                    role: r.id.clone(),
                    name: format!("员工{id}"),
                    celestial_style: None,
                    ..Default::default()
                },
                role: r,
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    let mut rx = runtime.subscribe();
    let origin = ThreadId::new();
    runtime
        .send(&"c1".into(), origin.clone(), human(), "写一份 CPI 点评")
        .await
        .unwrap();
    let mut events = until_agent_turn_end(&mut rx, "c1").await;
    let task = events
        .iter()
        .find_map(|e| match e {
            RuntimeEvent::TaskChanged { task } => Some(task.clone()),
            _ => None,
        })
        .expect("应建了任务");
    assert!(task.needs_approval, "研究员岗位配了 approve_completion");
    if !events
        .iter()
        .any(|e| matches!(e, RuntimeEvent::TurnFinished { agent_id, .. } if agent_id.as_str() == "w1"))
    {
        events = until_agent_turn_end(&mut rx, "w1").await;
    }
    drop(events);
    let work_thread = task.thread_id.clone().unwrap();
    let brief = runtime.store().thread_messages(&work_thread, None, 10).await.unwrap();
    let Body::Text { text, .. } = &brief[0].body else {
        panic!()
    };
    assert!(text.contains("这个任务做完要人验收"), "{text}");

    let w1 = Author::Agent { agent_id: "w1".into() };
    let submit = |result: &str| crate::TaskUpdate {
        status: Some(ip_core::TaskStatus::Done),
        result: Some(result.into()),
        ..Default::default()
    };
    // 员工交回 done：变成待验收，发一张验收卡片。
    let pending = runtime.update_task(&task.id, submit("初稿"), &w1).await.unwrap();
    assert_eq!(pending.status, ip_core::TaskStatus::PendingApproval);
    let card = runtime.store().approvals(true, 10).await.unwrap();
    assert_eq!(card.len(), 1);
    assert_eq!(card[0].reason, "初稿");
    assert_eq!(card[0].options.len(), 2);
    assert_eq!(
        card[0].subject,
        ip_core::ApprovalSubject::TaskCompletion {
            agent_id: "w1".into(),
            task_id: task.id.clone(),
            thread_id: Some(work_thread.clone()),
        }
    );
    // 等验收时谁都不能直接改，也不能直接设成待验收。
    for (update, by) in [
        (submit("再交一次"), w1.clone()),
        (
            crate::TaskUpdate {
                status: Some(ip_core::TaskStatus::Cancelled),
                ..Default::default()
            },
            human(),
        ),
    ] {
        let err = runtime.update_task(&task.id, update, &by).await.unwrap_err();
        assert!(err.to_string().contains("验收"), "{err}");
    }
    // 派活的协调员还没被叫回来，派活的对话里也没有回报。
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(coord_model.requests().len(), 2);
    let back = runtime.store().thread_messages(&origin, None, 20).await.unwrap();
    assert!(back.iter().all(|m| m.notice != Some(ip_core::Notice::TaskReport)));

    // 打回：退回进行中，意见写进负责人的对话，负责人被叫回来改。
    let reworked = runtime
        .review_task(&task.id, false, &human(), Some("加上 PPI"))
        .await
        .unwrap();
    assert_eq!(reworked.status, ip_core::TaskStatus::InProgress);
    until_agent_turn_end(&mut rx, "w1").await;
    let work = runtime.store().thread_messages(&work_thread, None, 20).await.unwrap();
    let rework_note = work
        .iter()
        .find_map(|m| match (&m.body, m.notice) {
            (Body::Text { text, .. }, Some(ip_core::Notice::ApprovalAnswer)) => Some(text.clone()),
            _ => None,
        })
        .expect("打回的意见写进了负责人的对话");
    assert!(
        rework_note.contains("张三 验收没通过") && rework_note.contains("要改的：加上 PPI"),
        "{rework_note}"
    );
    assert_eq!(worker_model.requests().len(), 2);
    // 不在等验收时不能验收。
    assert!(runtime.review_task(&task.id, true, &human(), None).await.is_err());

    // 改好再交、通过：结项，回报派活的对话，协调员被叫回来汇总。
    runtime.update_task(&task.id, submit("初稿 + PPI"), &w1).await.unwrap();
    let done = runtime.review_task(&task.id, true, &human(), None).await.unwrap();
    assert_eq!(done.status, ip_core::TaskStatus::Done);
    until_agent_turn_end(&mut rx, "c1").await;
    let back = runtime.store().thread_messages(&origin, None, 20).await.unwrap();
    let report = back
        .iter()
        .find_map(|m| match (&m.body, m.notice) {
            (Body::Text { text, .. }, Some(ip_core::Notice::TaskReport)) => Some(text.clone()),
            _ => None,
        })
        .expect("通过后回报派活的对话");
    assert!(
        report.contains("已完成") && report.contains("张三 验收通过") && report.contains("结果：初稿 + PPI"),
        "{report}"
    );
    assert_eq!(coord_model.requests().len(), 3);
}

/// 人直接把要验收的任务设成 done 就是验收了，不发卡片；不要验收的任务员工交回 done 照旧直接结项。
#[tokio::test]
async fn humans_close_reviewed_tasks_directly() {
    let f = fixture(vec![ScriptedTurn::Text("收到".into())], memory_off()).await;
    f.spawn("a1", false);
    let new = |needs_approval: bool| crate::NewTask {
        title: "写周报".into(),
        role: Some("researcher".into()),
        needs_approval,
        ..Default::default()
    };
    let done = Some(ip_core::TaskStatus::Done);
    let reviewed = f.runtime.create_task(new(true), human()).await.unwrap();
    assert!(reviewed.needs_approval);
    let closed = f
        .runtime
        .update_task(
            &reviewed.id,
            crate::TaskUpdate {
                status: done,
                ..Default::default()
            },
            &human(),
        )
        .await
        .unwrap();
    assert_eq!(closed.status, ip_core::TaskStatus::Done);

    let plain = f.runtime.create_task(new(false), human()).await.unwrap();
    assert!(!plain.needs_approval);
    let closed = f
        .runtime
        .update_task(
            &plain.id,
            crate::TaskUpdate {
                status: done,
                ..Default::default()
            },
            &Author::Agent { agent_id: "a1".into() },
        )
        .await
        .unwrap();
    assert_eq!(closed.status, ip_core::TaskStatus::Done);
    assert!(f.runtime.store().approvals(true, 10).await.unwrap().is_empty());
    // 不能直接设成待验收。
    let err = f
        .runtime
        .update_task(
            &f.runtime.create_task(new(true), human()).await.unwrap().id,
            crate::TaskUpdate {
                status: Some(ip_core::TaskStatus::PendingApproval),
                ..Default::default()
            },
            &human(),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("pending_approval"), "{err}");
}

/// 在线改组织（D-42）：员工空闲时能停掉、从组织里拿掉；正在干活时拒绝；天体形态忙的时候也能改。
#[tokio::test]
async fn agents_can_be_removed_when_idle_and_restyled_anytime() {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let model = Arc::new(
        ScriptedModel::new([ScriptedTurn::Text("在写一篇长报告".into())]).with_delay(Duration::from_millis(300)),
    );
    let mut models = ModelRegistry::new();
    models.insert("fake", model.clone());
    let runtime = Runtime::new(store, models, memory_off());
    for id in ["a1", "a2"] {
        runtime
            .spawn_agent(AgentSetup {
                agent: agent(id),
                role: role("fake/m"),
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    let mut rx = runtime.subscribe();
    runtime
        .send(&"a1".into(), ThreadId::new(), human(), "写报告")
        .await
        .unwrap();
    // 正在干活：拒绝，形态照样能改。
    assert!(matches!(
        runtime.remove_agent(&"a1".into()).await,
        Err(RuntimeError::AgentBusy(_))
    ));
    let looks = Agent {
        id: "a1".into(),
        celestial_style: Some("saturn".into()),
        ..Default::default()
    };
    let styled = runtime.set_agent_looks(&looks).unwrap();
    assert_eq!(styled.celestial_style.as_deref(), Some("saturn"));
    until_agent_turn_end(&mut rx, "a1").await;
    let listed = runtime.agents();
    assert_eq!(listed[0].celestial_style.as_deref(), Some("saturn"));
    // 空闲了：能拿掉，之后发给他报“不存在”，派活也找不到他。
    let removed = runtime.remove_agent(&"a1".into()).await.unwrap();
    assert_eq!(removed.id.as_str(), "a1");
    assert_eq!(
        runtime.agents().iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["a2"]
    );
    assert!(matches!(
        runtime.send(&"a1".into(), ThreadId::new(), human(), "在吗").await,
        Err(RuntimeError::UnknownAgent(_))
    ));
    let err = runtime
        .create_task(
            crate::NewTask {
                title: "x".into(),
                assignee: Some("a1".into()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("a1"), "{err}");
    assert!(matches!(
        runtime.remove_agent(&"a1".into()).await,
        Err(RuntimeError::UnknownAgent(_))
    ));
    // 同一个 id 能再启动。
    runtime
        .spawn_agent(AgentSetup {
            agent: agent("a1"),
            role: role("fake/m"),
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    assert_eq!(runtime.agents().len(), 2);
}

/// 员工自报计划（D-45）：岗位开了 `report_plan` 才有 `update_plan`，交上来的计划按对话存下。
#[tokio::test]
async fn report_plan_role_gets_update_plan_and_the_plan_is_stored() {
    let call = ToolCall {
        id: "p1".into(),
        name: "update_plan".into(),
        arguments: r#"{"plan":[{"step":"取 CPI","status":"in_progress"},{"step":"选口径","status":"pending","needs_human":true},{"step":"写点评","status":"pending"}]}"#.into(),
    };
    let f = fixture(
        vec![
            ScriptedTurn::ToolCalls(vec![call]),
            ScriptedTurn::Text("开始取数".into()),
        ],
        memory_off(),
    )
    .await;
    let mut planner = role("fake/m");
    planner.report_plan = true;
    f.runtime
        .spawn_agent(AgentSetup {
            agent: agent("p1"),
            role: planner,
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    let mut rx = f.runtime.subscribe();
    let task = f
        .runtime
        .create_task(
            crate::NewTask {
                title: "写一份 CPI 点评".into(),
                assignee: Some("p1".into()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    let thread = task.thread_id.clone().unwrap();
    until_agent_turn_end(&mut rx, "p1").await;

    let offered: Vec<String> = f.model.requests()[0].tools.iter().map(|t| t.name.clone()).collect();
    assert!(offered.contains(&"update_plan".to_string()), "{offered:?}");
    let plans = f
        .runtime
        .store()
        .plans_for_threads(std::slice::from_ref(&thread))
        .await
        .unwrap();
    let plan = &plans[&thread];
    assert_eq!(plan.agent_id.as_str(), "p1");
    assert_eq!(plan.steps.len(), 3);
    assert!(plan.steps[1].needs_human);
    let history = f.runtime.store().thread_messages(&thread, None, 50).await.unwrap();
    assert!(
        history
            .iter()
            .any(|m| matches!(&m.body, Body::ToolResult { ok: true, output, .. } if output.contains("做完 0/3 步"))),
        "工具回了做到哪一步"
    );
    // 进度表里带上计划，进度按计划算：0 步做完、正在做第一步，算半步。
    let board = f.runtime.progress(ip_core::now_ms()).await.unwrap();
    let head = board.agents[0].headline.clone().unwrap();
    assert_eq!(head.plan.as_ref().map(Vec::len), Some(3));
    assert_eq!(head.fraction, Some(0.17));
    assert!(head.basis.starts_with("按员工自报的计划"), "{}", head.basis);

    // 没开 report_plan 的岗位不给这个工具。
    let g = fixture(vec![ScriptedTurn::Text("好".into())], memory_off()).await;
    g.spawn("a1", false);
    let mut rx = g.runtime.subscribe();
    g.runtime
        .send(&"a1".into(), ThreadId::new(), human(), "你好")
        .await
        .unwrap();
    until_agent_turn_end(&mut rx, "a1").await;
    assert!(g.model.requests()[0].tools.iter().all(|t| t.name != "update_plan"));
}

/// 叫停（D-49）：正在做的一轮马上停、排着的清掉，留一句说明、记一行不成功的轮次；员工照常接后来的活。
#[tokio::test]
async fn stop_cancels_the_running_turn_and_drops_queued_work() {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    // 每片之间等 300 毫秒，一轮要一秒多，来得及叫停。
    let model = Arc::new(
        ScriptedModel::new(vec![ScriptedTurn::Text("一二三四五六七八九十甲乙丙丁".into())])
            .with_delay(Duration::from_millis(300)),
    );
    let mut models = ModelRegistry::new();
    models.insert("fake", model.clone());
    let f = Fixture {
        _dir: dir,
        runtime: Runtime::new(store, models, memory_off()),
        model,
        workspace: tempfile::tempdir().unwrap(),
    };
    f.spawn("a1", false);
    let id = AgentId::from("a1");

    // 手上没活时什么都不做。
    let idle = f.runtime.stop_agent(&id, "张三").unwrap();
    assert_eq!(idle, crate::StopOutcome::default());
    assert!(f.runtime.stop_agent(&"ghost".into(), "张三").is_err());

    let mut rx = f.runtime.subscribe();
    let (a, b) = (ThreadId::new(), ThreadId::new());
    f.runtime.send(&id, a.clone(), human(), "写长文").await.unwrap();
    loop {
        let e = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(&e, RuntimeEvent::TurnStarted { thread_id, .. } if thread_id == &a) {
            break;
        }
    }
    f.runtime.send(&id, b.clone(), human(), "再写一篇").await.unwrap();
    let outcome = f.runtime.stop_agent(&id, "张三").unwrap();
    assert_eq!(outcome.running.as_ref(), Some(&a));
    assert_eq!(outcome.queued, vec![b.clone()]);

    let cancelled = loop {
        let e = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        match e {
            RuntimeEvent::TurnCancelled {
                thread_id, by, dropped, ..
            } => break (thread_id, by, dropped),
            RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. } => panic!("叫停的不该做完：{e:?}"),
            _ => {}
        }
    };
    assert_eq!(cancelled, (a.clone(), "张三".to_string(), vec![b.clone()]));
    let history = f.runtime.store().thread_messages(&a, None, 50).await.unwrap();
    assert!(
        history.iter().any(|m| m.notice == Some(Notice::TurnCancelled)),
        "对话里留一句：{history:?}"
    );
    assert!(
        f.runtime
            .store()
            .thread_messages(&b, None, 50)
            .await
            .unwrap()
            .iter()
            .all(|m| !matches!(m.author, Author::Agent { .. })),
        "排着的没开始"
    );
    let turns = f
        .runtime
        .store()
        .turns_in_threads(std::slice::from_ref(&a))
        .await
        .unwrap();
    assert_eq!(turns.len(), 1);
    assert!(
        !turns[0].ok && turns[0].error.as_deref() == Some("被 张三 叫停"),
        "{turns:?}"
    );
    let live = f.runtime.live_snapshot();
    assert!(live.running.is_empty() && live.queued.is_empty(), "{live:?}");

    // 员工没停：后来的活照常做，最空闲的还是他（待办数清回 0）。
    let c = ThreadId::new();
    f.runtime.send(&id, c.clone(), human(), "简单说").await.unwrap();
    let seen = until_agent_turn_end(&mut rx, "a1").await;
    assert!(
        matches!(seen.last(), Some(RuntimeEvent::TurnFinished { thread_id, .. }) if thread_id == &c),
        "{seen:?}"
    );
    f.runtime.shutdown().await;
}

/// 慢模型的测试台：每片之间等 300 毫秒，一轮一秒多，来得及暂停和叫停。
async fn slow_fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let model = Arc::new(
        ScriptedModel::new(vec![ScriptedTurn::Text("一二三四五六七八九十甲乙丙丁".into())])
            .with_delay(Duration::from_millis(300)),
    );
    let mut models = ModelRegistry::new();
    models.insert("fake", model.clone());
    Fixture {
        _dir: dir,
        runtime: Runtime::new(store, models, memory_off()),
        model,
        workspace: tempfile::tempdir().unwrap(),
    }
}

/// 收事件，直到 `pick` 认出一个；途中有一轮做完或失败就报错。
async fn wait_for<T>(
    rx: &mut broadcast::Receiver<RuntimeEvent>,
    mut pick: impl FnMut(&RuntimeEvent) -> Option<T>,
) -> T {
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等待事件超时")
            .unwrap();
        if let Some(t) = pick(&e) {
            return t;
        }
    }
}

#[tokio::test]
async fn pause_stops_the_turn_keeps_the_queue_and_resume_carries_on() {
    let f = slow_fixture().await;
    f.spawn("a1", false);
    let id = AgentId::from("a1");
    assert!(f.runtime.pause_agent(&"ghost".into(), "张三", false).is_err());

    let mut rx = f.runtime.subscribe();
    let (a, b) = (ThreadId::new(), ThreadId::new());
    f.runtime.send(&id, a.clone(), human(), "写长文").await.unwrap();
    wait_for(&mut rx, |e| {
        matches!(e, RuntimeEvent::TurnStarted { thread_id, .. } if thread_id == &a).then_some(())
    })
    .await;

    let paused = f.runtime.pause_agent(&id, "张三", false).unwrap();
    assert_eq!(paused.len(), 1);
    assert_eq!(paused[0].paused_by.as_deref(), Some("张三"));
    // 再暂停一次不换暂停人，也不重复发事件。
    assert_eq!(f.runtime.pause_agent(&id, "李四", false).unwrap(), paused);
    assert_eq!(f.runtime.paused_agents(), paused);

    let cancelled = wait_for(&mut rx, |e| match e {
        RuntimeEvent::TurnCancelled {
            thread_id, by, paused, ..
        } => Some((thread_id.clone(), by.clone(), *paused)),
        RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. } => panic!("暂停的不该做完：{e:?}"),
        _ => None,
    })
    .await;
    assert_eq!(cancelled, (a.clone(), "张三".to_string(), true));
    let turns = f
        .runtime
        .store()
        .turns_in_threads(std::slice::from_ref(&a))
        .await
        .unwrap();
    assert!(
        turns.len() == 1 && turns[0].error.as_deref() == Some("被 张三 暂停"),
        "{turns:?}"
    );

    // 暂停期间来的消息排着，不开始。
    f.runtime.send(&id, b.clone(), human(), "再写一篇").await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    while let Ok(e) = rx.try_recv() {
        assert!(
            !matches!(e, RuntimeEvent::TurnStarted { .. }),
            "暂停中不该开新一轮：{e:?}"
        );
    }
    let live = f.runtime.live_snapshot();
    assert!(live.running.is_empty(), "{live:?}");
    assert_eq!(
        live.queued[&id],
        vec![a.clone(), b.clone()],
        "被打断的和新来的都排着：{live:?}"
    );

    // 恢复：被打断的那轮重做，排着的接着做。
    assert_eq!(f.runtime.resume_agent(&id, false).unwrap().len(), 1);
    assert!(f.runtime.paused_agents().is_empty());
    let mut finished = Vec::new();
    while finished.len() < 2 {
        let t = wait_for(&mut rx, |e| match e {
            RuntimeEvent::TurnFinished { thread_id, .. } => Some(thread_id.clone()),
            RuntimeEvent::TurnFailed { .. } | RuntimeEvent::TurnCancelled { .. } => panic!("{e:?}"),
            _ => None,
        })
        .await;
        finished.push(t);
    }
    assert_eq!(finished, vec![a.clone(), b.clone()]);
    f.runtime.shutdown().await;
}

#[tokio::test]
async fn stop_while_paused_drops_the_queue() {
    let f = slow_fixture().await;
    f.spawn("a1", false);
    let id = AgentId::from("a1");
    let mut rx = f.runtime.subscribe();

    f.runtime.pause_agent(&id, "张三", false).unwrap();
    let a = ThreadId::new();
    f.runtime.send(&id, a.clone(), human(), "写长文").await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let outcome = f.runtime.stop_agent(&id, "张三").unwrap();
    assert_eq!(outcome.running, None);
    assert_eq!(outcome.queued, vec![a.clone()]);

    // 叫停以后还在暂停；恢复后什么都不做，再来的活照常做。
    assert_eq!(f.runtime.paused_agents().len(), 1);
    f.runtime.resume_agent(&id, false).unwrap();
    let c = ThreadId::new();
    f.runtime.send(&id, c.clone(), human(), "简单说").await.unwrap();
    let seen = until_agent_turn_end(&mut rx, "a1").await;
    assert!(
        seen.iter()
            .all(|e| !matches!(e, RuntimeEvent::TurnStarted { thread_id, .. } if thread_id == &a)),
        "叫停的那条不该开始：{seen:?}"
    );
    assert!(
        matches!(seen.last(), Some(RuntimeEvent::TurnFinished { thread_id, .. }) if thread_id == &c),
        "{seen:?}"
    );
    f.runtime.shutdown().await;
}

#[tokio::test]
async fn pause_and_stop_cascade_to_sub_agents() {
    let f = slow_fixture().await;
    f.spawn("lead", false);
    for sub in ["s2", "s1"] {
        f.runtime
            .spawn_agent(AgentSetup {
                agent: Agent {
                    lead: Some("lead".into()),
                    ..agent(sub)
                },
                role: role("fake/m"),
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    f.spawn("other", false);
    let lead = AgentId::from("lead");

    // 不连带时只停组长自己。
    assert_eq!(f.runtime.pause_agent(&lead, "张三", false).unwrap().len(), 1);
    f.runtime.resume_agent(&lead, false).unwrap();

    let paused = f.runtime.pause_agent(&lead, "张三", true).unwrap();
    let ids: Vec<_> = paused.iter().map(|p| p.agent_id.as_str().to_string()).collect();
    assert_eq!(ids, ["lead", "s1", "s2"]);
    assert_eq!(f.runtime.paused_agents(), paused);

    let resumed = f.runtime.resume_agent(&lead, true).unwrap();
    assert_eq!(resumed.len(), 3);
    assert!(resumed.iter().all(|p| p.paused_by.is_none()));
    assert!(f.runtime.paused_agents().is_empty());

    // 连带叫停：小兵手上的活一起停。
    let mut rx = f.runtime.subscribe();
    let t = ThreadId::new();
    f.runtime
        .send(&"s1".into(), t.clone(), human(), "写长文")
        .await
        .unwrap();
    wait_for(&mut rx, |e| {
        matches!(e, RuntimeEvent::TurnStarted { thread_id, .. } if thread_id == &t).then_some(())
    })
    .await;
    let outcome = f.runtime.stop_agent_with(&lead, "张三", true).unwrap();
    assert_eq!(outcome.running, None);
    assert_eq!(outcome.sub_agents, vec![AgentId::from("s1"), AgentId::from("s2")]);
    let (thread, agent) = wait_for(&mut rx, |e| match e {
        RuntimeEvent::TurnCancelled {
            thread_id, agent_id, ..
        } => Some((thread_id.clone(), agent_id.clone())),
        _ => None,
    })
    .await;
    assert_eq!((thread, agent.as_str()), (t, "s1"));
    f.runtime.shutdown().await;
}

/// 冷启动（F-25）：同模型的老岗位攒了历史，新岗位的第一个任务就有进度和预计时刻，标成借来的。
#[tokio::test]
async fn new_role_borrows_progress_history_from_the_same_model() {
    use crate::progress::{BaselineSource, ProgressPhase};
    use ip_core::{Task, TaskStatus};
    use ip_store::TurnRecord;
    let f = fixture(Vec::new(), memory_off()).await;
    let mut old = role("fake/m");
    old.id = "old".into();
    let mut new = role("fake/m");
    new.id = "new".into();
    new.name = Some("新岗".into());
    for (id, r) in [("o1", old), ("n1", new)] {
        f.runtime
            .spawn_agent(AgentSetup {
                agent: Agent {
                    id: id.into(),
                    role: r.id.clone(),
                    name: format!("员工{id}"),
                    ..Default::default()
                },
                role: r,
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    let store = f.runtime.store();
    let now = ip_core::now_ms();
    let task = |id: &str, role: &str, agent: &str, status: TaskStatus, at: i64| Task {
        id: id.into(),
        title: format!("任务{id}"),
        description: String::new(),
        status,
        role: Some(role.into()),
        assignee: Some(agent.into()),
        thread_id: Some(format!("th-{id}").into()),
        origin_thread_id: None,
        result: None,
        depth: 0,
        created_by: human(),
        created_at_ms: at,
        updated_at_ms: at + 10_000,
        due_ms: None,
        blocked_since_ms: None,
        needs_approval: false,
    };
    // 老岗位：3 个做完的任务，各一轮 4 步、4 秒。
    for i in 0..3 {
        let at = now - 600_000 + i * 60_000;
        let id = format!("d{i}");
        store
            .put_task(task(&id, "old", "o1", TaskStatus::Done, at))
            .await
            .unwrap();
        for j in 0..2 {
            store
                .record_turn(TurnRecord {
                    agent_id: "o1".into(),
                    role_id: "old".into(),
                    thread_id: format!("th-{id}").into(),
                    started_ms: at + 1 + j * 4_000,
                    finished_ms: at + 1 + j * 4_000 + 4_000,
                    steps: 4,
                    ok: true,
                    cost_usd: 0.0,
                    error: None,
                })
                .await
                .unwrap();
        }
    }
    // 新岗位的第一个任务，排在收件箱里。
    let first = task("n", "new", "n1", TaskStatus::InProgress, now - 1_000);
    store.put_task(first.clone()).await.unwrap();
    f.runtime
        .shared
        .live
        .queue(&"n1".into(), first.thread_id.as_ref().unwrap());

    let board = f.runtime.progress(now).await.unwrap();
    let n1 = board.agents.iter().find(|a| a.agent_id.as_str() == "n1").unwrap();
    assert_eq!(n1.phase, ProgressPhase::Queued);
    let head = n1.headline.as_ref().unwrap();
    assert_eq!(head.baseline, Some(BaselineSource::SameModel));
    assert_eq!(head.steps_expected, Some(8));
    // 每步 1 秒，还剩 8 步。
    assert_eq!(head.eta_ms, Some(now + 8_000));
    assert!(head.basis.contains("借同样用 fake/m 的岗位"), "{}", head.basis);
    // 老岗位自己的不借。
    let o1 = board.agents.iter().find(|a| a.agent_id.as_str() == "o1").unwrap();
    assert!(o1.headline.is_none());
}
