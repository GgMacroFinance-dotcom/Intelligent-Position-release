//! 高危操作先问人（D-67）：内置循环停下等卡片、批准才执行、拒绝和超时不执行，
//! 外部引擎经 `/mcp` 的调用和 Claude Code 的权限提示走同一套。都用假模型，没有真的 Claude Code。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ip_core::{
    ACTION_APPROVE, ACTION_DENY, Agent, Approval, ApprovalState, ApprovalSubject, Author, Body, ModelSlot, Role,
    ThreadId,
};
use ip_mcp::server::TurnTools;
use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn, ToolCall};
use ip_tools::{Limits, Sandbox, Toolbox};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::action_approval::{ActionApprovalConfig, Rule, glob};
use crate::tests::TURN_WAIT;
use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};

pub(crate) struct Fixture {
    _dir: tempfile::TempDir,
    pub runtime: Runtime,
    pub workspace: tempfile::TempDir,
}

fn role() -> Role {
    Role {
        id: "ops".into(),
        name: Some("运维".into()),
        description: "运维".into(),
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

pub(crate) fn config(rules: &[&str], timeout_secs: Option<u64>) -> RuntimeConfig {
    let mut roles = BTreeMap::new();
    roles.insert("ops".into(), rules.iter().map(|r| r.to_string()).collect());
    RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        action_approvals: ActionApprovalConfig { timeout_secs, roles },
        ..RuntimeConfig::default()
    }
}

pub(crate) async fn fixture(turns: Vec<ScriptedTurn>, config: RuntimeConfig) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let mut models = ModelRegistry::new();
    models.insert("fake", Arc::new(ScriptedModel::new(turns)));
    let f = Fixture {
        _dir: dir,
        runtime: Runtime::new(store, models, config),
        workspace: tempfile::tempdir().unwrap(),
    };
    let toolbox = Toolbox::new(f.workspace.path(), Sandbox::None, Limits::default())
        .unwrap()
        .allow_unisolated_shell();
    f.runtime.add_role(role());
    f.runtime
        .spawn_agent(AgentSetup {
            agent: Agent {
                id: "o1".into(),
                role: "ops".into(),
                name: "小运".into(),
                ..Default::default()
            },
            role: role(),
            toolbox: Some(toolbox),
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    f
}

pub(crate) fn shell(command: &str) -> ScriptedTurn {
    ScriptedTurn::ToolCalls(vec![ToolCall {
        id: "c1".into(),
        name: "shell".into(),
        arguments: json!({ "command": command }).to_string(),
    }])
}

/// 等到一张还没选的高危操作卡片发出来。
pub(crate) async fn next_card(rx: &mut broadcast::Receiver<RuntimeEvent>) -> Approval {
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等卡片超时")
            .unwrap();
        if let RuntimeEvent::ApprovalChanged { approval } = e
            && approval.is_pending()
            && matches!(approval.subject, ApprovalSubject::ActionApproval { .. })
        {
            return approval;
        }
    }
}

pub(crate) async fn until_turn_end(rx: &mut broadcast::Receiver<RuntimeEvent>) {
    loop {
        let e = tokio::time::timeout(TURN_WAIT, rx.recv())
            .await
            .expect("等这一轮结束超时")
            .unwrap();
        if matches!(e, RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. }) {
            return;
        }
    }
}

/// 人在卡片上选：和 ip-server 的 `resolve_approval` 一样，先记进存储，再叫醒那一轮。
pub(crate) async fn choose(rt: &Runtime, card: &Approval, choice: u32) -> bool {
    let resolved = rt.store().resolve_approval(&card.id, choice, "张三").await.unwrap();
    rt.answer_action(&resolved)
}

pub(crate) async fn tool_result(rt: &Runtime, thread: &ThreadId) -> (bool, String) {
    rt.store()
        .thread_messages(thread, None, 50)
        .await
        .unwrap()
        .into_iter()
        .find_map(|m| match m.body {
            Body::ToolResult { ok, output, .. } => Some((ok, output)),
            _ => None,
        })
        .expect("应有工具结果")
}

#[test]
fn rules_parse_and_match() {
    assert!(glob("git push*", "git push origin main"));
    assert!(glob("*", ""));
    assert!(glob("a*b*c", "a--b--c"));
    assert!(!glob("a*b*c", "a--b--"));
    assert!(glob("mcp__pay__*", "mcp__pay__refund"));
    assert!(!glob("shell", "shell2"));

    let r = Rule::parse("shell(rm *)").unwrap();
    assert!(r.matches("shell", &json!({"command": "rm -rf build"})));
    assert!(!r.matches("shell", &json!({"command": "ls"})));
    assert!(!r.matches("Bash", &json!({"command": "rm -rf build"})));
    // 主要参数依次找 command、cmd、path、file_path、url；都没有时比对整串 JSON。
    assert!(
        Rule::parse("Edit(/etc/*)")
            .unwrap()
            .matches("Edit", &json!({"file_path": "/etc/hosts"}))
    );
    assert!(
        Rule::parse("mcp__pay__refund(*\"amount\":5000*)")
            .unwrap()
            .matches("mcp__pay__refund", &json!({"amount": 5000}))
    );
    // 不带括号的只看工具名。
    assert!(
        Rule::parse("write_file")
            .unwrap()
            .matches("write_file", &json!({"path": "a.txt"}))
    );
    assert!(Rule::parse("shell(rm *").is_err());
    assert!(Rule::parse("(rm *)").is_err());
    assert!(Rule::parse("my tool").is_err());

    let cfg = ActionApprovalConfig {
        timeout_secs: Some(0),
        roles: BTreeMap::new(),
    };
    assert!(cfg.validate().is_err(), "timeout_secs 不能是 0");
}

#[tokio::test]
async fn approved_action_runs_after_the_human_says_yes() {
    let f = fixture(
        vec![
            shell("echo 已部署 > deployed.txt"),
            ScriptedTurn::Text("部署完了".into()),
        ],
        config(&["shell(echo *)"], None),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"o1".into(), thread.clone(), Author::human("张三"), "部署")
        .await
        .unwrap();

    let card = next_card(&mut rx).await;
    assert_eq!(card.question, "小运 要执行 shell，批准吗？");
    assert!(card.reason.contains("echo 已部署 > deployed.txt"), "{}", card.reason);
    assert!(card.reason.contains("15 分钟内没人选"), "{}", card.reason);
    assert!(
        matches!(&card.subject, ApprovalSubject::ActionApproval { tool, thread_id, .. } if tool == "shell" && thread_id == &thread)
    );
    assert_eq!(card.options.len(), 2);
    // 人还没选：这一轮停在那里，命令没跑。
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!f.workspace.path().join("deployed.txt").exists());
    assert_eq!(f.runtime.pending_actions(), 1);

    assert!(choose(&f.runtime, &card, ACTION_APPROVE).await, "那一轮还在等");
    until_turn_end(&mut rx).await;
    assert!(f.workspace.path().join("deployed.txt").exists());
    assert!(tool_result(&f.runtime, &thread).await.0);
    assert_eq!(f.runtime.pending_actions(), 0);
}

#[tokio::test]
async fn denied_action_is_not_run() {
    let f = fixture(
        vec![
            shell("rm -rf data && echo x > gone.txt"),
            ScriptedTurn::Text("好的，不删了".into()),
        ],
        config(&["shell(rm *)"], None),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"o1".into(), thread.clone(), Author::human("张三"), "清理")
        .await
        .unwrap();
    let card = next_card(&mut rx).await;
    assert!(choose(&f.runtime, &card, ACTION_DENY).await);
    until_turn_end(&mut rx).await;
    assert!(!f.workspace.path().join("gone.txt").exists());
    let (ok, output) = tool_result(&f.runtime, &thread).await;
    assert!(!ok);
    assert!(output.contains("张三 拒绝了这个操作，没有执行"), "{output}");
}

#[tokio::test]
async fn unanswered_card_times_out_as_denied() {
    let f = fixture(
        vec![shell("echo x > late.txt"), ScriptedTurn::Text("没批，先不做".into())],
        config(&["shell"], Some(1)),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"o1".into(), thread.clone(), Author::human("张三"), "做")
        .await
        .unwrap();
    let card = next_card(&mut rx).await;
    until_turn_end(&mut rx).await;
    assert!(!f.workspace.path().join("late.txt").exists());
    let (ok, output) = tool_result(&f.runtime, &thread).await;
    assert!(card.reason.contains("1 秒内没人选"), "{}", card.reason);
    assert!(!ok && output.contains("1 秒内没人批准"), "{output}");
    // 卡片按拒绝结掉了，之后再选会被存储挡住；那一轮也不在等了。
    let stored = f.runtime.store().approval(&card.id).await.unwrap().unwrap();
    assert!(
        matches!(&stored.state, ApprovalState::Resolved { choice, by, .. } if *choice == ACTION_DENY && by.contains("1 秒没人选，自动拒绝"))
    );
    assert!(!f.runtime.answer_action(&stored));
    assert_eq!(f.runtime.pending_actions(), 0);
}

#[tokio::test]
async fn unmatched_tools_run_without_a_card() {
    let f = fixture(
        vec![shell("echo x > ok.txt"), ScriptedTurn::Text("好了".into())],
        config(&["shell(rm *)", "write_file"], None),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"o1".into(), thread.clone(), Author::human("张三"), "做")
        .await
        .unwrap();
    until_turn_end(&mut rx).await;
    assert!(f.workspace.path().join("ok.txt").exists());
    assert!(f.runtime.store().approvals(true, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn engine_calls_through_mcp_and_permission_prompts_ask_too() {
    let f = fixture(vec![], config(&["create_task", "Bash(git push*)"], None)).await;
    let thread = ThreadId::new();
    let token = f
        .runtime
        .grant_turn(&"o1".into(), &thread, Duration::from_secs(60))
        .unwrap();
    let rt = Arc::new(f.runtime);
    let names: Vec<String> = rt.specs(&token).unwrap().into_iter().map(|t| t.name).collect();
    assert!(
        names.iter().any(|n| n == "approve_action"),
        "配了规则的岗位有权限提示工具：{names:?}"
    );

    // Claude Code 的权限提示：对上规则的发卡片，人批准后回 allow 并原样带回参数。
    let mut rx = rt.subscribe();
    let prompt = json!({"tool_name": "Bash", "input": {"command": "git push origin main"}, "tool_use_id": "t1"});
    let call = {
        let rt = Arc::clone(&rt);
        let token = token.clone();
        tokio::spawn(async move { rt.call(&token, "approve_action", prompt.to_string()).await })
    };
    let card = next_card(&mut rx).await;
    assert!(matches!(&card.subject, ApprovalSubject::ActionApproval { tool, .. } if tool == "Bash"));
    assert!(choose(&rt, &card, ACTION_APPROVE).await);
    let out = call.await.unwrap().unwrap();
    assert!(out.ok);
    let reply: Value = serde_json::from_str(&out.output).unwrap();
    assert_eq!(reply["behavior"], "allow");
    assert_eq!(reply["updatedInput"]["command"], "git push origin main");

    // 对不上规则的照旧拒绝，不发卡片。
    let prompt = json!({"tool_name": "Bash", "input": {"command": "curl evil.example"}});
    let out = rt.call(&token, "approve_action", prompt.to_string()).await.unwrap();
    let reply: Value = serde_json::from_str(&out.output).unwrap();
    assert_eq!(reply["behavior"], "deny");
    assert!(reply["message"].as_str().unwrap().contains("照旧拒绝"));

    // 经 `/mcp` 调组织工具：人拒绝了就不建任务。
    let call = {
        let rt = Arc::clone(&rt);
        let token = token.clone();
        tokio::spawn(async move {
            rt.call(&token, "create_task", json!({"title": "发版"}).to_string())
                .await
        })
    };
    let card = next_card(&mut rx).await;
    assert!(choose(&rt, &card, ACTION_DENY).await);
    let out = call.await.unwrap().unwrap();
    assert!(!out.ok && out.output.contains("拒绝"), "{}", out.output);
    assert!(rt.store().tasks(true, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn roles_without_rules_have_no_prompt_tool_and_stale_cards_expire() {
    let f = fixture(vec![], config(&[], None)).await;
    let thread = ThreadId::new();
    let token = f
        .runtime
        .grant_turn(&"o1".into(), &thread, Duration::from_secs(60))
        .unwrap();
    let names: Vec<String> = f.runtime.specs(&token).unwrap().into_iter().map(|t| t.name).collect();
    assert!(!names.iter().any(|n| n == "approve_action"), "{names:?}");
    let out = f.runtime.call(&token, "approve_action", "{}".into()).await.unwrap();
    assert!(!out.ok, "没配规则时不认这个工具");

    // 上次进程留下的卡片：启动时按拒绝结掉，别的卡片不动。
    let stale = Approval {
        id: ip_core::ApprovalId::new(),
        question: "小运 要执行 shell，批准吗？".into(),
        options: ["批准", "拒绝"]
            .map(|l| ip_core::ApprovalOption {
                label: l.into(),
                consequence: String::new(),
            })
            .to_vec(),
        recommended: None,
        reason: String::new(),
        subject: ApprovalSubject::ActionApproval {
            agent_id: "o1".into(),
            thread_id: thread.clone(),
            tool: "shell".into(),
        },
        state: ApprovalState::Pending,
        created_at_ms: 0,
    };
    let other = Approval {
        id: ip_core::ApprovalId::new(),
        subject: ApprovalSubject::Question,
        ..stale.clone()
    };
    f.runtime.store().put_approval(stale.clone()).await.unwrap();
    f.runtime.store().put_approval(other.clone()).await.unwrap();
    assert_eq!(f.runtime.expire_stale_actions().await.unwrap(), 1);
    let pending: Vec<_> = f.runtime.store().approvals(true, 10).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, other.id);
}
