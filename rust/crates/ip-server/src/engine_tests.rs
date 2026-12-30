//! 外部引擎端到端：用假的 `codex`、`claude`（同一个 bash 脚本）跑通 D-20 到 D-25 和 D-36。
//!
//! 假引擎把每次调用的参数、标准输入、环境变量记到文件里，再输出事先写好的 JSONL；
//! 需要时执行一段场景脚本（睡过头、往 stderr 写错误、用 curl 调 `/mcp`）。

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, Author, Body, ModelSlot, Notice, OrgSpec, Role, TaskStatus, ThreadId};
use ip_models::ModelRegistry;
use ip_runtime::{AgentSetup, NewTask, Runtime, RuntimeConfig, RuntimeEvent};
use ip_tools::{Limits, Sandbox, Toolbox};
use tokio::net::TcpListener;
use tokio::sync::broadcast;

use crate::{App, router};

const FAKE_ENGINE: &str = r#"#!/usr/bin/env bash
dir="__DIR__"
n=$(( $(cat "$dir/calls" 2>/dev/null || echo 0) + 1 ))
echo "$n" > "$dir/calls"
printf '%s\n' "$@" > "$dir/args.$n"
cat > "$dir/stdin.$n"
env > "$dir/env.$n"
pwd > "$dir/pwd.$n"
if [ -f "$dir/script.$n.sh" ]; then source "$dir/script.$n.sh"; fi
if [ -f "$dir/out.$n.jsonl" ]; then cat "$dir/out.$n.jsonl"; fi
exit "$(cat "$dir/exit.$n" 2>/dev/null || echo 0)"
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    /// 假引擎的记录和场景文件。
    fake: PathBuf,
    data: PathBuf,
    workspace: PathBuf,
    app: App,
}

impl Fixture {
    /// 第 `n` 次调用要输出的 JSONL。
    fn out(&self, n: u32, lines: &[serde_json::Value]) {
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(self.fake.join(format!("out.{n}.jsonl")), text).unwrap();
    }

    /// 第 `n` 次调用先执行的 bash 片段。
    fn script(&self, n: u32, body: &str) {
        std::fs::write(self.fake.join(format!("script.{n}.sh")), body).unwrap();
    }

    fn exit(&self, n: u32, code: i32) {
        std::fs::write(self.fake.join(format!("exit.{n}")), code.to_string()).unwrap();
    }

    fn recorded(&self, what: &str, n: u32) -> String {
        std::fs::read_to_string(self.fake.join(format!("{what}.{n}"))).unwrap_or_default()
    }

    fn runtime(&self) -> &Runtime {
        self.app.runtime()
    }
}

/// 一个运维测试员工 ops-1，岗位用 Codex 引擎；服务在本机随机端口上监听，`/mcp` 可用。
async fn fixture(codex: serde_json::Value) -> Fixture {
    fixture_with("codex", |bin, home_root| {
        let mut config = codex;
        config["command"] = serde_json::Value::String(bin.display().to_string());
        ip_engines::CodexEngine::new(
            serde_json::from_value(config).unwrap(),
            ip_engines::Auth::ApiKey(None),
            home_root,
        )
    })
    .await
}

/// 同上，岗位用 Claude Code 引擎，API key 是 `sk-ant-test`。
async fn claude_fixture(claude: serde_json::Value) -> Fixture {
    fixture_with("claude", |bin, home_root| {
        let mut config = claude;
        config["command"] = serde_json::Value::String(bin.display().to_string());
        config["api_key_env"] = "ANTHROPIC_API_KEY".into();
        let config: ip_engines::ClaudeCodeConfig = serde_json::from_value(config).unwrap();
        config.validate().unwrap();
        ip_engines::ClaudeCodeEngine::new(config, ip_engines::Auth::ApiKey(Some("sk-ant-test".into())), home_root)
    })
    .await
}

/// `engine` 拿到假引擎可执行文件的路径和 `data_dir/engines`，造出这个岗位的引擎。
async fn fixture_with(
    program: &str,
    engine: impl FnOnce(&Path, PathBuf) -> Arc<dyn ip_runtime::engine::Engine>,
) -> Fixture {
    fixture_approving(program, &[], None, engine).await
}

/// 同上，岗位 ops 在 `action_approvals` 里配了 `rules`（D-67），等人 `timeout_secs` 秒。
async fn fixture_approving(
    program: &str,
    rules: &[&str],
    timeout_secs: Option<u64>,
    engine: impl FnOnce(&Path, PathBuf) -> Arc<dyn ip_runtime::engine::Engine>,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("fake");
    let data = dir.path().join("data");
    let workspace = dir.path().join("project");
    for d in [&fake, &data, &workspace] {
        std::fs::create_dir_all(d).unwrap();
    }
    let bin = fake.join(program);
    std::fs::write(&bin, FAKE_ENGINE.replace("__DIR__", &fake.display().to_string())).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let engine = engine(&bin, data.join("engines"));

    let store = ip_store::testing::store_at(data.join("ip.db")).await;
    let mut action_approvals = ip_runtime::action_approval::ActionApprovalConfig {
        timeout_secs,
        ..Default::default()
    };
    if !rules.is_empty() {
        action_approvals
            .roles
            .insert("ops".into(), rules.iter().map(|r| r.to_string()).collect());
    }
    let rc = RuntimeConfig {
        org_prompt: "组织规则：结论先行。".into(),
        action_approvals,
        ..RuntimeConfig::default()
    };
    let runtime = Runtime::new(store, ModelRegistry::new(), rc);
    let role = Role {
        id: "ops".into(),
        name: Some("运维测试".into()),
        description: "维护服务器，修测试。".into(),
        model: ModelSlot {
            default: "unused/m".into(),
            escalate: None,
        },
        budget_per_day_usd: None,
        coordinator: false,
        approve_completion: false,
        report_plan: false,
        spawn_sub_agents: false,
        max_sub_agents: None,
        squad_name: None,
    };
    runtime
        .spawn_agent(AgentSetup {
            agent: Agent {
                id: "ops-1".into(),
                role: "ops".into(),
                name: "小维".into(),
                celestial_style: None,
                ..Default::default()
            },
            role: role.clone(),
            toolbox: Some(Toolbox::new(&workspace, Sandbox::None, Limits::default()).unwrap()),
            mcp: None,
            data: None,
            engine: Some(engine),
        })
        .unwrap();
    let app = App::new(runtime, OrgSpec { roles: vec![role] }, None);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    app.runtime()
        .set_mcp_url(format!("http://127.0.0.1:{}/mcp", addr.port()));
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    Fixture {
        _dir: dir,
        fake,
        data,
        workspace,
        app,
    }
}

/// 等 ops-1 的一轮结束，返回结束事件。
async fn turn_end(rx: &mut broadcast::Receiver<RuntimeEvent>) -> RuntimeEvent {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), rx.recv())
            .await
            .expect("等一轮结束超时")
            .unwrap();
        if matches!(&event, RuntimeEvent::TurnFinished { agent_id, .. } | RuntimeEvent::TurnFailed { agent_id, .. } if agent_id.as_str() == "ops-1")
        {
            return event;
        }
    }
}

fn human() -> Author {
    Author::human("张三")
}

/// 第一轮带系统提示词新开会话，第二轮用 resume 续接、只交新消息；Codex 的输出按 D-24 记进对话，用量按价格计费。
#[tokio::test]
async fn codex_turns_resume_with_only_new_messages() {
    let f = fixture(serde_json::json!({
        "model": "codex-test",
        "price": {"input": 1.0, "cached_input": 0.5, "output": 2.0}
    }))
    .await;
    f.out(
        1,
        &[
            serde_json::json!({"type": "thread.started", "thread_id": "sess-1"}),
            serde_json::json!({"type": "turn.started"}),
            serde_json::json!({"type": "item.completed", "item": {"id": "i1", "type": "reasoning", "text": "想一想"}}),
            serde_json::json!({"type": "item.completed", "item": {"id": "i2", "type": "command_execution", "command": "sh test.sh", "aggregated_output": "FAIL: growth", "exit_code": 1, "status": "failed"}}),
            serde_json::json!({"type": "item.completed", "item": {"id": "i3", "type": "file_change", "changes": [{"path": "growth.sh", "kind": "update"}], "status": "completed"}}),
            serde_json::json!({"type": "item.completed", "item": {"id": "i4", "type": "agent_message", "text": "修好了，测试通过。"}}),
            serde_json::json!({"type": "turn.completed", "usage": {"input_tokens": 1_000_000, "cached_input_tokens": 400_000, "cache_write_input_tokens": 150_000, "output_tokens": 100_000}}),
        ],
    );
    f.out(
        2,
        &[
            serde_json::json!({"type": "item.completed", "item": {"id": "j1", "type": "agent_message", "text": "再跑一遍也通过。"}}),
            // 续接时 Codex 报的是整个会话的累计用量（backlog E-10）：这一轮自己只有 20 万输入（10 万命中缓存）、1 万输出。
            // 这一轮省略缓存写入量，不代表上一轮累计值归零。
            serde_json::json!({"type": "turn.completed", "usage": {"input_tokens": 1_200_000, "cached_input_tokens": 500_000, "output_tokens": 110_000}}),
        ],
    );
    // 第三轮报了用量之后又报失败：这一轮的用量照记，但不能在第四轮再记一次。
    f.out(
        3,
        &[
            serde_json::json!({"type": "turn.completed", "usage": {"input_tokens": 1_300_000, "cached_input_tokens": 500_000, "cache_write_input_tokens": 180_000, "output_tokens": 110_000}}),
            serde_json::json!({"type": "turn.failed", "error": {"message": "额度不足"}}),
        ],
    );
    f.out(
        4,
        &[
            serde_json::json!({"type": "item.completed", "item": {"id": "k1", "type": "agent_message", "text": "好了。"}}),
            serde_json::json!({"type": "turn.completed", "usage": {"input_tokens": 1_300_000, "cached_input_tokens": 500_000, "output_tokens": 120_000}}),
        ],
    );
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let thread = ThreadId::new();
    rt.send(&"ops-1".into(), thread.clone(), human(), "测试挂了，看看")
        .await
        .unwrap();
    let RuntimeEvent::TurnFinished { cost_usd, steps, .. } = turn_end(&mut rx).await else {
        panic!(
            "第一轮应成功：{:?}",
            rt.store().thread_messages(&thread, None, 20).await
        )
    };
    // 60 万新输入 × 1 + 40 万缓存 × 0.5 + 10 万输出 × 2，每百万 token。
    assert!((cost_usd - 1.0).abs() < 1e-9, "{cost_usd}");
    assert_eq!(steps, 3, "两次工具调用加一条回复");

    let args = f.recorded("args", 1);
    assert!(args.starts_with("exec\n--json\n"), "{args}");
    assert!(
        args.contains("\n-m\ncodex-test\n") && !args.contains("resume"),
        "{args}"
    );
    assert!(args.contains("mcp_servers.ip.url=\"http://127.0.0.1:"), "{args}");
    let stdin = f.recorded("stdin", 1);
    assert!(
        stdin.contains("组织规则：结论先行。") && stdin.contains("张三（") && stdin.contains(" UTC）：测试挂了，看看"),
        "{stdin}"
    );
    let env = f.recorded("env", 1);
    let home = f.data.join("engines/ops-1");
    assert!(
        env.contains(&format!("CODEX_HOME={}", home.join("codex").display())),
        "{env}"
    );
    assert!(env.contains(&format!("HOME={}", home.display())), "{env}");
    assert!(env.contains("IP_MCP_TOKEN=ipt_"), "{env}");
    assert_eq!(f.recorded("pwd", 1).trim(), f.workspace.display().to_string());

    let messages = rt.store().thread_messages(&thread, None, 20).await.unwrap();
    let bodies: Vec<String> = messages
        .iter()
        .map(|m| match &m.body {
            Body::Text { text, .. } => format!("text:{text}"),
            Body::ToolCall { name, .. } => format!("call:{name}"),
            Body::ToolResult { ok, .. } => format!("result:{ok}"),
            Body::Summary { .. } => "summary".into(),
        })
        .collect();
    assert_eq!(
        bodies,
        [
            "text:测试挂了，看看",
            "call:codex.shell",
            "result:false",
            "call:codex.edit",
            "result:true",
            "text:修好了，测试通过。"
        ]
    );
    assert!(messages[1..].iter().all(|m| m.author
        == Author::Agent {
            agent_id: "ops-1".into()
        }));

    rt.send(&"ops-1".into(), thread.clone(), human(), "再跑一遍")
        .await
        .unwrap();
    let RuntimeEvent::TurnFinished { usage, cost_usd, .. } = turn_end(&mut rx).await else {
        panic!("第二轮应当正常结束")
    };
    // 只记这一轮的差值：0.1（没命中的输入）+ 0.05（命中缓存的输入）+ 0.02（输出）。
    assert_eq!(
        (usage.prompt_tokens, usage.cached_tokens, usage.completion_tokens),
        (200_000, 100_000, 10_000)
    );
    assert_eq!(usage.cache_write_tokens, 0);
    assert!((cost_usd - 0.17).abs() < 1e-9, "{cost_usd}");
    let args = f.recorded("args", 2);
    assert!(args.contains("\nresume\nsess-1\n-\n"), "{args}");
    let stdin = f.recorded("stdin", 2);
    // 每条消息带发送时间：张三（2026-11-14 周六 13:22 UTC）：再跑一遍
    let stdin = stdin.trim();
    assert!(
        stdin.lines().count() == 1 && stdin.starts_with("张三（") && stdin.ends_with(" UTC）：再跑一遍"),
        "续接时只交新消息，不再带系统提示词和旧消息：{stdin}"
    );

    let spend = rt.spend_today().await.unwrap();
    assert!((spend.roles[&"ops".into()] - 1.17).abs() < 1e-9, "{spend:?}");

    // 第三轮失败：10 万输入照记（0.1），累计用量也存下来。
    rt.send(&"ops-1".into(), thread.clone(), human(), "还有一处")
        .await
        .unwrap();
    assert!(matches!(turn_end(&mut rx).await, RuntimeEvent::TurnFailed { .. }));
    let spend = rt.spend_today().await.unwrap();
    assert!((spend.roles[&"ops".into()] - 1.27).abs() < 1e-9, "{spend:?}");
    let session = rt
        .store()
        .engine_session(&"ops-1".into(), &thread)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(session.used.prompt_tokens, 1_300_000);
    assert_eq!(session.used.cache_write_tokens, 180_000);

    // 第四轮：只多了 1 万输出（0.02），第三轮的 10 万输入没有被再记一次。
    rt.send(&"ops-1".into(), thread.clone(), human(), "再试一次")
        .await
        .unwrap();
    let RuntimeEvent::TurnFinished { usage, .. } = turn_end(&mut rx).await else {
        panic!("第四轮应当正常结束")
    };
    assert_eq!((usage.prompt_tokens, usage.completion_tokens), (0, 10_000));
    assert!(f.recorded("args", 4).contains("\nresume\nsess-1\n-\n"));
    let spend = rt.spend_today().await.unwrap();
    assert!((spend.roles[&"ops".into()] - 1.29).abs() < 1e-9, "{spend:?}");
}

/// 超时整组终止，异常退出带上 stderr；派给它的任务标为受阻，原因写回派活的对话。
#[tokio::test]
async fn failed_codex_turns_block_the_task() {
    let f = fixture(serde_json::json!({"turn_timeout_secs": 1})).await;
    f.script(1, "sleep 30\n");
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let origin = ThreadId::new();
    let task = rt
        .create_task(
            NewTask {
                title: "修 growth 测试".into(),
                assignee: Some("ops-1".into()),
                origin_thread_id: Some(origin.clone()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    let began = std::time::Instant::now();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("应当超时失败")
    };
    assert!(error.contains("超过 1 秒"), "{error}");
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "超时后应立即终止，不等 sleep 30"
    );
    let task = rt.store().task(&task.id).await.unwrap().unwrap();
    assert_eq!(task.status, TaskStatus::Blocked);
    let back = rt.store().thread_messages(&origin, None, 10).await.unwrap();
    assert!(back.iter().any(|m| m.notice == Some(Notice::TaskReport)), "{back:?}");
    let work = rt
        .store()
        .thread_messages(task.thread_id.as_ref().unwrap(), None, 10)
        .await
        .unwrap();
    assert!(work.iter().any(|m| m.notice == Some(Notice::TurnFailed)), "{work:?}");

    f.script(2, "echo 'boom: 没有登录' >&2\n");
    f.exit(2, 3);
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "在吗")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("应当失败")
    };
    assert!(
        error.contains("异常退出") && error.contains("boom: 没有登录"),
        "{error}"
    );
}

/// codex-cli 0.169.0 中途会报 `error`（如 WebSocket 连不上时的 `Reconnecting... 5/5`），随后改走 HTTPS 照样跑完。
/// 跑完了就算成功；没有 `turn.completed` 才算失败，失败原因里带上最后一条错误（2026-11-14 真实验收时看到）。
#[tokio::test]
async fn transient_codex_errors_do_not_fail_the_turn() {
    let f = fixture(serde_json::json!({})).await;
    let retry =
        serde_json::json!({"type": "error", "message": "Reconnecting... 5/5 (stream disconnected before completion)"});
    f.out(
        1,
        &[
            serde_json::json!({"type": "thread.started", "thread_id": "sess-9"}),
            retry.clone(),
            serde_json::json!({"type": "item.completed", "item": {"id": "i1", "type": "agent_message", "text": "测试已修好。"}}),
            serde_json::json!({"type": "turn.completed", "usage": {"input_tokens": 100, "cached_input_tokens": 40, "cache_write_input_tokens": 50, "output_tokens": 10}}),
        ],
    );
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "测试挂了")
        .await
        .unwrap();
    let RuntimeEvent::TurnFinished { usage, .. } = turn_end(&mut rx).await else {
        panic!("中途的 error 不该让这一轮失败")
    };
    assert_eq!((usage.cached_tokens, usage.cache_write_tokens), (40, 50));

    f.out(2, std::slice::from_ref(&retry));
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "再试一次")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("没有 turn.completed 应当失败")
    };
    assert!(
        error.contains("缺少 turn.completed") && error.contains("最后一条错误：Reconnecting... 5/5"),
        "{error}"
    );
}

/// Codex 通过 `/mcp` 调 `update_task` 交回任务：任务完成，结果回到派活的对话（D-19、M2-6 的流程骨架）。
#[tokio::test]
async fn codex_hands_back_a_task_through_mcp() {
    let f = fixture(serde_json::json!({})).await;
    f.script(
        1,
        r#"
for a in "$@"; do
  case "$a" in mcp_servers.ip.url=*) url="${a#mcp_servers.ip.url=}"; url="${url//\"/}";; esac
done
# 派活说明的格式：你被分派了任务「…」（id: <任务 id>），派活人：…
task=$(grep -o '（id: [A-Za-z0-9_-]*），派活人' "$dir/stdin.$n" | head -1 | sed -e 's/（id: //' -e 's/），派活人//')
hdr=(-H "Authorization: Bearer $IP_MCP_TOKEN" -H "Content-Type: application/json" -H "Accept: application/json, text/event-stream")
curl -s "${hdr[@]}" -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fake-codex","version":"0"}}}' "$url" > "$dir/init.$n"
curl -s "${hdr[@]}" -d "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"update_task\",\"arguments\":{\"task_id\":\"$task\",\"status\":\"done\",\"result\":\"growth 测试已修复\"}}}" "$url" > "$dir/call.$n"
"#,
    );
    f.out(
        1,
        &[
            serde_json::json!({"type": "thread.started", "thread_id": "sess-9"}),
            serde_json::json!({"type": "item.completed", "item": {"id": "k1", "type": "mcp_tool_call", "server": "ip", "tool": "update_task", "arguments": {"status": "done"}, "result": {"content": [{"type": "text", "text": "任务已更新"}]}, "status": "completed"}}),
            serde_json::json!({"type": "item.completed", "item": {"id": "k2", "type": "agent_message", "text": "已交回。"}}),
            serde_json::json!({"type": "turn.completed", "usage": {"input_tokens": 10, "output_tokens": 5}}),
        ],
    );
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let origin = ThreadId::new();
    let task = rt
        .create_task(
            NewTask {
                title: "修 growth 测试".into(),
                assignee: Some("ops-1".into()),
                origin_thread_id: Some(origin.clone()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    let end = turn_end(&mut rx).await;
    assert!(
        matches!(end, RuntimeEvent::TurnFinished { .. }),
        "{end:?}\ninit: {}\ncall: {}",
        f.recorded("init", 1),
        f.recorded("call", 1)
    );
    let call = f.recorded("call", 1);
    let task = rt.store().task(&task.id).await.unwrap().unwrap();
    assert_eq!(task.status, TaskStatus::Done, "{call}");
    assert_eq!(task.result.as_deref(), Some("growth 测试已修复"));
    let back = rt.store().thread_messages(&origin, None, 10).await.unwrap();
    assert!(
        back.iter()
            .any(|m| m.notice == Some(Notice::TaskReport) && format!("{:?}", m.body).contains("growth 测试已修复")),
        "{back:?}"
    );
    // 一轮结束后，令牌还有 60 秒宽限期，之后作废。
    let env = f.recorded("env", 1);
    let token = env.lines().find_map(|l| l.strip_prefix("IP_MCP_TOKEN=")).unwrap();
    assert!(rt.turn_token_valid(token));
}

/// 假 claude 的场景脚本：把 `--append-system-prompt-file` 指的文件抄一份（一轮结束后引擎会删掉它）。
const COPY_PROMPT: &str = r#"
prev=""
for a in "$@"; do
  if [ "$prev" = "--append-system-prompt-file" ]; then cp "$a" "$dir/prompt.$n"; fi
  prev="$a"
done
"#;

/// Claude Code：系统提示词放文件、新消息走标准输入；第二轮 `--resume` 续接、只交新消息。
/// 输出按 stream-json 记进对话；用量按价格计费，不用它自己报的累计 `total_cost_usd`。
#[tokio::test]
async fn claude_code_turns_resume_with_only_new_messages() {
    let f = claude_fixture(serde_json::json!({
        "model": "claude-test",
        "allowed_tools": ["Bash(sh test.sh)"],
        "price": {"input": 1.0, "cached_input": 0.5, "output": 2.0}
    }))
    .await;
    f.script(1, COPY_PROMPT);
    f.script(2, COPY_PROMPT);
    f.out(
        1,
        &[
            serde_json::json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "sess-c1", "tools": ["Bash", "Edit", "Read"], "mcp_servers": [{"name": "ip", "status": "connected"}], "model": "claude-test", "permissionMode": "acceptEdits"}),
            serde_json::json!({"type": "assistant", "message": {"id": "msg_1", "role": "assistant", "content": [{"type": "text", "text": "我先跑一下测试。"}]}, "parent_tool_use_id": null, "session_id": "sess-c1"}),
            serde_json::json!({"type": "assistant", "message": {"id": "msg_1", "role": "assistant", "content": [{"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "sh test.sh", "description": "跑测试"}}]}, "parent_tool_use_id": null, "session_id": "sess-c1"}),
            serde_json::json!({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_1", "type": "tool_result", "content": "FAIL: growth", "is_error": true}]}, "parent_tool_use_id": null, "session_id": "sess-c1"}),
            serde_json::json!({"type": "assistant", "message": {"id": "msg_2", "role": "assistant", "content": [{"type": "thinking", "thinking": "改一行"}, {"type": "tool_use", "id": "toolu_2", "name": "Edit", "input": {"file_path": "growth.sh", "old_string": "a", "new_string": "b"}}]}, "parent_tool_use_id": null, "session_id": "sess-c1"}),
            serde_json::json!({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_2", "type": "tool_result", "content": "The file growth.sh has been updated.", "is_error": false}]}, "parent_tool_use_id": null, "session_id": "sess-c1"}),
            serde_json::json!({"type": "assistant", "message": {"id": "msg_3", "role": "assistant", "content": [{"type": "text", "text": "修好了，测试通过。"}]}, "parent_tool_use_id": null, "session_id": "sess-c1"}),
            serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "num_turns": 3, "result": "修好了，测试通过。", "session_id": "sess-c1", "total_cost_usd": 42.0, "usage": {"input_tokens": 600_000, "cache_read_input_tokens": 400_000, "cache_creation_input_tokens": 0, "output_tokens": 100_000}}),
        ],
    );
    f.out(
        2,
        &[
            serde_json::json!({"type": "system", "subtype": "init", "session_id": "sess-c1", "mcp_servers": []}),
            serde_json::json!({"type": "assistant", "message": {"id": "msg_4", "content": [{"type": "text", "text": "再跑一遍也通过。"}]}, "parent_tool_use_id": null}),
            // 续接时 total_cost_usd 是整个会话的累计，usage 只算这一次。
            serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "session_id": "sess-c1", "total_cost_usd": 84.0, "usage": {"input_tokens": 0, "output_tokens": 0}}),
        ],
    );
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let thread = ThreadId::new();
    rt.send(&"ops-1".into(), thread.clone(), human(), "测试挂了，看看")
        .await
        .unwrap();
    let RuntimeEvent::TurnFinished { cost_usd, steps, .. } = turn_end(&mut rx).await else {
        panic!(
            "第一轮应成功：{:?}",
            rt.store().thread_messages(&thread, None, 20).await
        )
    };
    // 60 万新输入 × 1 + 40 万缓存 × 0.5 + 10 万输出 × 2，每百万 token。
    assert!((cost_usd - 1.0).abs() < 1e-9, "{cost_usd}");
    assert_eq!(steps, 4, "两次工具调用加两条回复");

    let args = f.recorded("args", 1);
    assert!(
        args.starts_with("-p\n--bare\n--restricted\n--output-format\nstream-json\n--verbose\n"),
        "{args}"
    );
    assert!(
        args.contains("\n--permission-mode\nacceptEdits\n--permission-prompts\nnone\n--tools\nBash,Edit,Read\n--strict-mcp-config\n"),
        "{args}"
    );
    assert!(
        args.contains("\n--model\nclaude-test\n") && !args.contains("--resume"),
        "{args}"
    );
    assert!(
        args.contains("\"url\":\"http://127.0.0.1:") && args.contains("Bearer ${IP_MCP_TOKEN}"),
        "{args}"
    );
    assert!(
        args.ends_with("--allowedTools\nmcp__ip\n--allowedTools\nBash(sh test.sh)\n"),
        "{args}"
    );
    assert!(!args.contains("ipt_"), "本轮令牌不进参数：{args}");
    assert!(f.recorded("prompt", 1).contains("组织规则：结论先行。"));
    let prompts = f.data.join("engines/ops-1/prompts");
    assert_eq!(
        std::fs::read_dir(&prompts).unwrap().count(),
        0,
        "一轮结束后删掉提示词文件"
    );
    let stdin = f.recorded("stdin", 1);
    assert!(
        stdin.contains("张三（") && stdin.contains(" UTC）：测试挂了，看看") && !stdin.contains("组织规则"),
        "系统提示词不走标准输入：{stdin}"
    );
    let env = f.recorded("env", 1);
    let home = f.data.join("engines/ops-1");
    for want in [
        format!("HOME={}", home.display()),
        format!("CLAUDE_CONFIG_DIR={}", home.join("claude").display()),
        "ANTHROPIC_API_KEY=sk-ant-test".into(),
        "IP_MCP_TOKEN=ipt_".into(),
        "DISABLE_AUTOUPDATER=1".into(),
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1".into(),
    ] {
        assert!(env.contains(&want), "缺 {want}：{env}");
    }
    assert!(!env.contains("CARGO"), "harness 自己的环境变量不交给引擎：{env}");
    assert_eq!(f.recorded("pwd", 1).trim(), f.workspace.display().to_string());

    let messages = rt.store().thread_messages(&thread, None, 20).await.unwrap();
    let bodies: Vec<String> = messages
        .iter()
        .map(|m| match &m.body {
            Body::Text { text, .. } => format!("text:{text}"),
            Body::ToolCall { name, .. } => format!("call:{name}"),
            Body::ToolResult { ok, .. } => format!("result:{ok}"),
            Body::Summary { .. } => "summary".into(),
        })
        .collect();
    assert_eq!(
        bodies,
        [
            "text:测试挂了，看看",
            "text:我先跑一下测试。",
            "call:claude.Bash",
            "result:false",
            "call:claude.Edit",
            "result:true",
            "text:修好了，测试通过。"
        ]
    );
    assert!(messages[1..].iter().all(|m| m.author
        == Author::Agent {
            agent_id: "ops-1".into()
        }));

    rt.send(&"ops-1".into(), thread.clone(), human(), "再跑一遍")
        .await
        .unwrap();
    assert!(matches!(turn_end(&mut rx).await, RuntimeEvent::TurnFinished { .. }));
    let args = f.recorded("args", 2);
    assert!(args.ends_with("\n--resume\nsess-c1\n"), "{args}");
    assert!(
        f.recorded("prompt", 2).contains("组织规则：结论先行。"),
        "续接时也给系统提示词（压缩上下文后要用）"
    );
    let stdin = f.recorded("stdin", 2);
    let stdin = stdin.trim();
    assert!(
        stdin.lines().count() == 1 && stdin.starts_with("张三（") && stdin.ends_with(" UTC）：再跑一遍"),
        "续接时只交新消息：{stdin}"
    );
    let spend = rt.spend_today().await.unwrap();
    assert!(
        (spend.roles[&"ops".into()] - 1.0).abs() < 1e-9,
        "第二轮用量是 0，不能按累计的 total_cost_usd 记：{spend:?}"
    );
    // 引擎会话表里的累计用量：第一轮的加上第二轮的（第二轮是 0）。
    let session = rt
        .store()
        .engine_session(&"ops-1".into(), &thread)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(session.engine, "claude_code");
    assert_eq!(
        (
            session.used.prompt_tokens,
            session.used.cached_tokens,
            session.used.completion_tokens
        ),
        (1_000_000, 400_000, 100_000)
    );
}

/// Claude Code 报错、没报结束、续接时找不到会话：这一轮失败，原因写清楚。
#[tokio::test]
async fn failed_claude_code_turns_explain_why() {
    let f = claude_fixture(serde_json::json!({})).await;
    let rt = f.runtime();
    let mut rx = rt.subscribe();

    // 模型接口报错：subtype 还是 success，is_error 为 true，退出码 1。
    f.out(
        1,
        &[
            serde_json::json!({"type": "system", "subtype": "init", "session_id": "s1", "mcp_servers": [{"name": "ip", "status": "connected"}]}),
            serde_json::json!({"type": "result", "subtype": "success", "is_error": true, "api_error_status": 400, "result": "API Error: 400 请求不对", "session_id": "s1", "usage": {"input_tokens": 0, "output_tokens": 0}}),
        ],
    );
    f.exit(1, 1);
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "在吗")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("应当失败")
    };
    assert!(error.contains("Claude Code 报错：API Error: 400 请求不对"), "{error}");

    // 正常退出却没有 result：失败，附上组织工具没连上的提示。
    f.out(
        2,
        &[
            serde_json::json!({"type": "system", "subtype": "init", "session_id": "s2", "mcp_servers": [{"name": "ip", "status": "failed"}]}),
            serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "做了一半"}]}, "parent_tool_use_id": null}),
        ],
    );
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "再试")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("没有 result 应当失败")
    };
    assert!(
        error.contains("缺少 result") && error.contains("MCP 服务器 ip 没连上（failed）"),
        "{error}"
    );

    // 续接时找不到会话：result 里没有文字，原因只在 stderr 里（Claude Code 2.1.330 的行为）。
    f.out(
        3,
        &[serde_json::json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "result": null, "session_id": "s3", "usage": {"input_tokens": 0, "output_tokens": 0}})],
    );
    f.script(3, "echo 'No conversation found with session ID: s0' >&2\n");
    f.exit(3, 1);
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "还在吗")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("应当失败")
    };
    assert!(
        error.contains("error_during_execution") && error.contains("No conversation found with session ID: s0"),
        "{error}"
    );
}

/// Claude Code 按 `--mcp-config` 连 `/mcp`（令牌从环境变量展开）、调 `update_task` 交回任务。
#[tokio::test]
async fn claude_code_hands_back_a_task_through_mcp() {
    let f = claude_fixture(serde_json::json!({})).await;
    f.script(
        1,
        r##"
prev=""
for a in "$@"; do
  if [ "$prev" = "--mcp-config" ]; then
    url=$(printf '%s' "$a" | grep -o '"url":"[^"]*"' | sed -e 's/^"url":"//' -e 's/"$//')
    auth=$(printf '%s' "$a" | grep -o 'Bearer [^"]*')
  fi
  prev="$a"
done
# 和 Claude Code 一样，把 ${IP_MCP_TOKEN} 换成环境变量的值。
pat='${IP_MCP_TOKEN}'
auth="${auth/"$pat"/$IP_MCP_TOKEN}"
task=$(grep -o '（id: [A-Za-z0-9_-]*），派活人' "$dir/stdin.$n" | head -1 | sed -e 's/（id: //' -e 's/），派活人//')
hdr=(-H "Authorization: $auth" -H "Content-Type: application/json" -H "Accept: application/json, text/event-stream")
curl -s "${hdr[@]}" -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fake-claude","version":"0"}}}' "$url" > "$dir/init.$n"
curl -s "${hdr[@]}" -d "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"update_task\",\"arguments\":{\"task_id\":\"$task\",\"status\":\"done\",\"result\":\"growth 测试已修复\"}}}" "$url" > "$dir/call.$n"
"##,
    );
    f.out(
        1,
        &[
            serde_json::json!({"type": "system", "subtype": "init", "session_id": "sess-m", "mcp_servers": [{"name": "ip", "status": "connected"}]}),
            serde_json::json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "toolu_m", "name": "mcp__ip__update_task", "input": {"status": "done"}}]}, "parent_tool_use_id": null}),
            serde_json::json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_m", "content": [{"type": "text", "text": "任务已更新"}]}]}, "parent_tool_use_id": null}),
            serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "已交回。"}]}, "parent_tool_use_id": null}),
            serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "session_id": "sess-m", "usage": {"input_tokens": 10, "output_tokens": 5}}),
        ],
    );
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let origin = ThreadId::new();
    let task = rt
        .create_task(
            NewTask {
                title: "修 growth 测试".into(),
                assignee: Some("ops-1".into()),
                origin_thread_id: Some(origin.clone()),
                ..Default::default()
            },
            human(),
        )
        .await
        .unwrap();
    let end = turn_end(&mut rx).await;
    assert!(
        matches!(end, RuntimeEvent::TurnFinished { .. }),
        "{end:?}\ninit: {}\ncall: {}",
        f.recorded("init", 1),
        f.recorded("call", 1)
    );
    let call = f.recorded("call", 1);
    let task = rt.store().task(&task.id).await.unwrap().unwrap();
    assert_eq!(task.status, TaskStatus::Done, "{call}");
    assert_eq!(task.result.as_deref(), Some("growth 测试已修复"));
    let back = rt.store().thread_messages(&origin, None, 10).await.unwrap();
    assert!(
        back.iter()
            .any(|m| m.notice == Some(Notice::TaskReport) && format!("{:?}", m.body).contains("growth 测试已修复")),
        "{back:?}"
    );
    let work = rt
        .store()
        .thread_messages(task.thread_id.as_ref().unwrap(), None, 10)
        .await
        .unwrap();
    assert!(
        work.iter()
            .any(|m| matches!(&m.body, Body::ToolCall { name, .. } if name == "mcp__ip__update_task")),
        "{work:?}"
    );
}

const ENGINE_CONFIG: &str = r#"
endpoints:
  deepseek: { base_url: https://api.deepseek.com/v1 }
roles:
  - id: ops
    description: 修测试。
    model: { default: deepseek/deepseek-chat }
engines:
  ops:
    kind: codex
    command: /opt/codex/bin/codex
    model: codex-test
    api_key_env: CODEX_API_KEY
    sandbox: read-only
    turn_timeout_secs: 600
agents:
  - { id: ops-1, role: ops, name: 小维 }
"#;

#[test]
fn engines_config_parses_and_is_checked() {
    let c = crate::Config::from_yaml(ENGINE_CONFIG).unwrap();
    let ip_engines::EngineConfig::Codex(codex) = &c.engines["ops"] else {
        panic!("应是 Codex")
    };
    assert_eq!(codex.command, "/opt/codex/bin/codex");
    assert_eq!(codex.sandbox, ip_engines::CodexSandbox::ReadOnly);
    assert_eq!((codex.turn_timeout_secs, codex.network), (600, false));

    // 用引擎的岗位不调 `model` 里的模型，端点写错也不拦。
    assert!(crate::Config::from_yaml(&ENGINE_CONFIG.replace("deepseek/deepseek-chat", "nowhere/m")).is_ok());
    for (from, to, why) in [
        ("engines:\n  ops:", "engines:\n  nobody:", "不存在的岗位"),
        ("kind: codex", "kind: claude", "不认识的引擎"),
        ("sandbox: read-only", "sandbox: danger-full-access", "不允许的沙箱级别"),
        ("turn_timeout_secs: 600", "turn_timeout: 600", "拼错的字段"),
        ("name: 小维 }", "name: 小维, tools: false }", "没有工作目录的员工"),
        (
            "description: 修测试。",
            "description: 修测试。\n    budget_per_day_usd: 5",
            "设了预算却没给引擎价格",
        ),
    ] {
        let text = ENGINE_CONFIG.replacen(from, to, 1);
        assert!(crate::Config::from_yaml(&text).is_err(), "{why} 应被拒绝");
    }
    let priced = ENGINE_CONFIG
        .replace(
            "description: 修测试。",
            "description: 修测试。\n    budget_per_day_usd: 5",
        )
        .replace(
            "turn_timeout_secs: 600",
            "turn_timeout_secs: 600\n    price: { input: 1.25, output: 10 }",
        );
    assert!(crate::Config::from_yaml(&priced).is_ok());
    assert!(crate::Config::from_yaml(&priced.replace("input: 1.25", "input: -1")).is_err());
}

const CLAUDE_CONFIG: &str = r#"
endpoints:
  deepseek: { base_url: https://api.deepseek.com/v1 }
roles:
  - id: ops
    description: 修测试。
    model: { default: deepseek/deepseek-chat }
engines:
  ops:
    kind: claude_code
    model: claude-test
    api_key_env: ANTHROPIC_API_KEY
    access: read-only
    allowed_tools: ["Bash(cargo test:*)"]
    turn_timeout_secs: 600
agents:
  - { id: ops-1, role: ops, name: 小维 }
"#;

#[test]
fn claude_code_config_parses_and_is_checked() {
    let c = crate::Config::from_yaml(CLAUDE_CONFIG).unwrap();
    let ip_engines::EngineConfig::ClaudeCode(claude) = &c.engines["ops"] else {
        panic!("应是 Claude Code")
    };
    assert_eq!(claude.command, "claude");
    assert_eq!(claude.access, ip_engines::ClaudeCodeAccess::ReadOnly);
    assert_eq!(claude.allowed_tools, ["Bash(cargo test:*)"]);
    assert_eq!(c.engines["ops"].label(), "Claude Code");
    assert_eq!(c.engines["ops"].api_key_env(), Some("ANTHROPIC_API_KEY"));
    for (from, to, why) in [
        ("    api_key_env: ANTHROPIC_API_KEY\n", "", "没有 api_key_env"),
        ("access: read-only", "access: full", "不认识的权限"),
        ("access: read-only", "sandbox: read-only", "Codex 的字段"),
        (
            "\"Bash(cargo test:*)\"",
            "\"--dangerously-skip-permissions\"",
            "会被当成参数的规则",
        ),
        ("model: claude-test", "model: --bare", "会被当成参数的模型名"),
        (
            "description: 修测试。",
            "description: 修测试。\n    budget_per_day_usd: 5",
            "设了预算却没给引擎价格",
        ),
    ] {
        let text = CLAUDE_CONFIG.replacen(from, to, 1);
        assert_ne!(text, CLAUDE_CONFIG, "{why}：替换没生效");
        assert!(crate::Config::from_yaml(&text).is_err(), "{why} 应被拒绝");
    }

    // Antigravity（D-65）：只能用订阅。
    let agy = CLAUDE_CONFIG
        .replacen("kind: claude_code", "kind: antigravity", 1)
        .replacen("    api_key_env: ANTHROPIC_API_KEY\n", "    auth: subscription\n", 1)
        .replacen("    model: claude-test\n", "", 1)
        .replacen("    allowed_tools: [\"Bash(cargo test:*)\"]\n", "", 1);
    let c = crate::Config::from_yaml(&agy).unwrap_or_else(|e| panic!("{e}\n{agy}"));
    assert_eq!(c.engines["ops"].label(), "Antigravity");
    assert_eq!(c.engines["ops"].cli_kind(), ip_engines::CliKind::Antigravity);
    assert!(
        crate::Config::from_yaml(&agy.replacen("    auth: subscription\n", "", 1)).is_err(),
        "Antigravity 不写 auth: subscription"
    );

    // 用订阅（D-64）：不写 api_key_env；不能写 price、不能设岗位预算；owner_ids 的渠道要存在。
    let sub = CLAUDE_CONFIG.replacen("    api_key_env: ANTHROPIC_API_KEY\n", "    auth: subscription\n", 1);
    let c = crate::Config::from_yaml(&sub).unwrap();
    assert_eq!(c.engines["ops"].auth(), ip_engines::AuthMode::Subscription);
    assert_eq!(c.engines["ops"].api_key_env(), None);
    for (from, to, why) in [
        (
            "auth: subscription\n",
            "auth: subscription\n    api_key_env: K\n",
            "订阅和 API key 一起写",
        ),
        (
            "auth: subscription\n",
            "auth: subscription\n    price: { input: 1, output: 1 }\n",
            "订阅写了价格",
        ),
        (
            "auth: subscription\n",
            "auth: subscription\n    max_concurrency: 3\n",
            "订阅并发太多",
        ),
        (
            "description: 修测试。",
            "description: 修测试。\n    budget_per_day_usd: 5",
            "订阅岗位设了预算",
        ),
        (
            "agents:",
            "subscriptions: { owner_ids: [\"slack:U1\"] }\nagents:",
            "没有 slack 渠道",
        ),
        ("agents:", "subscriptions: { owner_ids: [\"U1\"] }\nagents:", "没写渠道"),
    ] {
        let text = sub.replacen(from, to, 1);
        assert_ne!(text, sub, "{why}：替换没生效");
        assert!(crate::Config::from_yaml(&text).is_err(), "{why} 应被拒绝");
    }
}

/// 用部署主人的订阅（D-64）：不给 API key、不加 `--bare`，配置目录指向订阅目录；
/// 只为主人工作：控制台的人和 `owner_ids` 里的渠道身份可以，别人发起的（含派活链上游）这一轮直接失败、不起进程。
#[tokio::test]
async fn subscription_engines_serve_only_the_owner() {
    let sub_dir = std::sync::Mutex::new(PathBuf::new());
    let f = fixture_with("claude", |bin, home_root| {
        let config: ip_engines::ClaudeCodeConfig = serde_json::from_value(serde_json::json!({
            "command": bin.display().to_string(),
            "auth": "subscription",
        }))
        .unwrap();
        config.validate().unwrap();
        let dir = home_root.parent().unwrap().join("subscriptions/claude-code");
        ip_engines::subscription::prepare(&dir, ip_engines::CliKind::ClaudeCode).unwrap();
        *sub_dir.lock().unwrap() = dir.clone();
        ip_engines::ClaudeCodeEngine::new(
            config,
            ip_engines::Auth::Subscription(ip_engines::Subscription {
                dir,
                owners: vec!["slack:UOWNER".into()],
            }),
            home_root,
        )
    })
    .await;
    let sub_dir = sub_dir.into_inner().unwrap();
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let ok_turn = |session: &str| {
        vec![
            serde_json::json!({"type": "system", "subtype": "init", "session_id": session, "mcp_servers": [{"name": "ip", "status": "connected"}]}),
            serde_json::json!({"type": "result", "subtype": "success", "is_error": false, "result": "好", "session_id": session, "usage": {"input_tokens": 1, "output_tokens": 1}}),
        ]
    };
    let slack = |name: &str, user: &str| Author::Human {
        name: name.into(),
        via: Some(ip_core::Via {
            channel: "slack".into(),
            user_id: user.into(),
        }),
    };

    // 控制台的人：照常跑，用订阅目录，不给 API key。
    f.out(1, &ok_turn("s1"));
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "在吗")
        .await
        .unwrap();
    assert!(matches!(turn_end(&mut rx).await, RuntimeEvent::TurnFinished { .. }));
    let env = f.recorded("env", 1);
    assert!(
        env.contains(&format!("CLAUDE_CONFIG_DIR={}\n", sub_dir.display())),
        "{env}"
    );
    assert!(
        !env.contains("ANTHROPIC_API_KEY") && env.contains("CLAUDE_CODE_DISABLE_CLAUDE_MDS=1"),
        "{env}"
    );
    let args = f.recorded("args", 1);
    assert!(!args.contains("--bare") && args.contains("--restricted"), "{args}");

    // 别人在 Slack 里发起：不起进程，直接失败并说明原因。
    rt.send(&"ops-1".into(), ThreadId::new(), slack("李四", "UOTHER"), "帮我查")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("别人发起的应当失败")
    };
    assert!(
        error.contains("只能为主人本人工作") && error.contains("李四"),
        "{error}"
    );
    assert_eq!(std::fs::read_to_string(f.fake.join("calls")).unwrap().trim(), "1");

    // 别人在派活的对话里提的需求，转成任务派过来：顺着 origin_thread_id 也认得出来。
    let origin = ThreadId::new();
    rt.post(origin.clone(), slack("李四", "UOTHER"), "让小维修一下测试")
        .await
        .unwrap();
    rt.create_task(
        NewTask {
            title: "修测试".into(),
            assignee: Some("ops-1".into()),
            origin_thread_id: Some(origin),
            ..Default::default()
        },
        human(),
    )
    .await
    .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("派活链上游有别人时应当失败")
    };
    assert!(error.contains("李四"), "{error}");
    assert_eq!(std::fs::read_to_string(f.fake.join("calls")).unwrap().trim(), "1");

    // 主人自己在 Slack 里：可以。没登录时报错附上该怎么办。
    f.out(
        2,
        &[serde_json::json!({"type": "result", "subtype": "success", "is_error": true, "result": "Not logged in · Please run /login", "session_id": "s2", "usage": {"input_tokens": 0, "output_tokens": 0}})],
    );
    f.exit(2, 1);
    rt.send(&"ops-1".into(), ThreadId::new(), slack("主人", "UOWNER"), "在吗")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("没登录应当失败")
    };
    assert!(error.contains("ip subscription login claude-code"), "{error}");
    assert_eq!(std::fs::read_to_string(f.fake.join("calls")).unwrap().trim(), "2");
}

/// 假的 `agy acp`：说 ACP（JSON-RPC 逐行），把收到的消息、参数、环境变量记到文件里（D-65）。
/// 有 `noauth` 文件时开会话回 `Authentication required`。
const FAKE_AGY: &str = r#"#!/usr/bin/env python3
import json, os, sys
d = "__DIR__"
n = int(open(f"{d}/calls").read()) + 1 if os.path.exists(f"{d}/calls") else 1
open(f"{d}/calls", "w").write(str(n))
open(f"{d}/args.{n}", "w").write("\n".join(sys.argv[1:]) + "\n")
open(f"{d}/env.{n}", "w").write("".join(f"{k}={v}\n" for k, v in os.environ.items()))
log = open(f"{d}/rpc.{n}", "w")
def send(m):
    sys.stdout.write(json.dumps(m, ensure_ascii=False) + "\n"); sys.stdout.flush()
def recv():
    line = sys.stdin.readline()
    if not line: sys.exit(0)
    m = json.loads(line); log.write(json.dumps(m, ensure_ascii=False) + "\n"); log.flush(); return m
def update(sid, u):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": u}})
next_id = [100]
def ask(params):
    next_id[0] += 1
    send({"jsonrpc": "2.0", "id": next_id[0], "method": "session/request_permission", "params": params})
    return recv()["result"]["outcome"]
opts = [{"optionId": "ok", "name": "允许", "kind": "allow_once"}, {"optionId": "always", "name": "总是", "kind": "allow_always"}, {"optionId": "no", "name": "拒绝", "kind": "reject_once"}]
cwd = os.getcwd()
while True:
    m = recv()
    method, mid, p = m.get("method"), m.get("id"), m.get("params", {})
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": True, "mcpCapabilities": {"http": True}}, "authMethods": []}})
    elif method in ("session/new", "session/load") and os.path.exists(f"{d}/noauth"):
        send({"jsonrpc": "2.0", "id": mid, "error": {"code": -32000, "message": "Authentication required"}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": "agy-s1"}})
    elif method == "session/load":
        update(p["sessionId"], {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "旧的问题"}})
        update(p["sessionId"], {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "旧的回复"}})
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/prompt" and os.path.exists(f"{d}/exec"):
        # 两条命令：git push（对上规则要问人）和 ls（不用问）。
        sid = p["sessionId"]
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "我来发版"}})
        outs = []
        for cid, cmd in (("e1", "git push origin main"), ("e2", "ls")):
            # agy 1.6.6 在 rawInput.CommandLine 里传命令。保留旧版的 command 和只带 id 的请求。
            call = {"toolCallId": cid, "title": "运行命令", "kind": "execute", "status": "pending"}
            if n == 1:
                call["rawInput"] = {"command": cmd}
            else:
                call["rawInput"] = {"CommandLine": cmd, "WaitMsBeforeAsync": 500, "toolSummary": "运行命令"}
            update(sid, {"sessionUpdate": "tool_call", **call})
            o = ask({"sessionId": sid, "toolCall": call if n == 2 else {"toolCallId": cid}, "options": opts})
            outs.append(o)
            ok = o.get("optionId") == "ok"
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": cid, "status": "completed" if ok else "failed", "rawOutput": "跑了" if ok else "被拒绝了"})
        open(f"{d}/outcomes.{n}", "w").write(json.dumps(outs))
        send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
    elif method == "session/prompt":
        sid = p["sessionId"]
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "我看"}})
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "看"}})
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "读 README", "kind": "read", "status": "pending", "locations": [{"path": cwd + "/README.md"}], "rawInput": {"path": "README.md"}})
        o1 = ask({"sessionId": sid, "toolCall": {"toolCallId": "c1"}, "options": opts})
        update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "README 的内容"}}]})
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": "c2", "title": "改 /etc/hosts", "kind": "edit", "status": "pending", "locations": [{"path": "/etc/hosts"}]})
        o2 = ask({"sessionId": sid, "toolCall": {"toolCallId": "c2"}, "options": opts})
        update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": "c2", "status": "failed", "rawOutput": "被拒绝了"})
        update(sid, {"sessionUpdate": "usage_update", "used": 100, "size": 1000})
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "做完了"}})
        open(f"{d}/outcomes.{n}", "w").write(json.dumps([o1, o2]))
        send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
"#;

/// 用部署主人的 Google Antigravity 订阅，经 ACP 调 `agy acp`（D-65）：每轮一个进程，`HOME` 是订阅目录、不给 API key；
/// 组织工具作为 HTTP MCP 服务器在 `session/new` 里交过去，令牌不进参数；回复片段拼成一条消息，工具调用和结果记进对话；
/// 权限请求按规则答：工作目录里的读放行（只选“允许一次”），工作目录外的改拒绝；续接用 `session/load`，重放的历史不记；
/// 没登录时说清楚怎么登录。
#[tokio::test]
async fn antigravity_turns_go_through_acp() {
    let sub_dir = std::sync::Mutex::new(PathBuf::new());
    let f = fixture_with("agy", |bin, home_root| {
        // fixture_with 写的是 bash 版的假引擎，换成说 ACP 的版本。
        std::fs::write(
            bin,
            FAKE_AGY.replace("__DIR__", &bin.parent().unwrap().display().to_string()),
        )
        .unwrap();
        let config: ip_engines::AntigravityConfig = serde_json::from_value(serde_json::json!({
            "command": bin.display().to_string(),
            "auth": "subscription",
        }))
        .unwrap();
        config.validate().unwrap();
        let dir = home_root.parent().unwrap().join("subscriptions/antigravity");
        ip_engines::subscription::prepare(&dir, ip_engines::CliKind::Antigravity).unwrap();
        *sub_dir.lock().unwrap() = dir.clone();
        ip_engines::AntigravityEngine::new(
            config,
            ip_engines::Auth::Subscription(ip_engines::Subscription { dir, owners: vec![] }),
            home_root,
        )
    })
    .await;
    let bin = f.fake.join("agy");
    let sub_dir = sub_dir.into_inner().unwrap();
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let thread = ThreadId::new();
    rt.send(&"ops-1".into(), thread.clone(), human(), "看看 README")
        .await
        .unwrap();
    let end = turn_end(&mut rx).await;
    let messages = rt.store().thread_messages(&thread, None, 50).await.unwrap();
    assert!(
        matches!(end, RuntimeEvent::TurnFinished { .. }),
        "{end:?}\n{messages:?}\nrpc: {}",
        f.recorded("rpc", 1)
    );

    let args = f.recorded("args", 1);
    assert_eq!(args, "acp\n--sandbox\n--disable-telemetry\n--process-per-session\n");
    let env = f.recorded("env", 1);
    assert!(env.contains(&format!("HOME={}\n", sub_dir.display())), "{env}");
    assert!(
        !env.contains("API_KEY") && !env.contains("ipt_"),
        "不给 API key，令牌不走环境变量：{env}"
    );
    let rpc = f.recorded("rpc", 1);
    let sent: Vec<serde_json::Value> = rpc.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(sent[0]["method"], "initialize");
    assert_eq!(sent[0]["params"]["clientCapabilities"]["terminal"], false);
    assert_eq!(sent[1]["method"], "session/new");
    let mcp = &sent[1]["params"]["mcpServers"][0];
    assert_eq!((mcp["type"].as_str(), mcp["name"].as_str()), (Some("http"), Some("ip")));
    assert!(mcp["url"].as_str().unwrap().ends_with("/mcp"), "{mcp}");
    assert!(
        mcp["headers"][0]["value"].as_str().unwrap().starts_with("Bearer ipt_"),
        "{mcp}"
    );
    assert_eq!(sent[2]["method"], "session/prompt");
    let prompt = sent[2]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(
        prompt.contains("组织规则：结论先行。") && prompt.contains("看看 README"),
        "第一轮带系统提示词：{prompt}"
    );
    let outcomes: serde_json::Value = serde_json::from_str(&f.recorded("outcomes", 1)).unwrap();
    assert_eq!(
        outcomes,
        serde_json::json!([{"outcome": "selected", "optionId": "ok"}, {"outcome": "selected", "optionId": "no"}]),
        "工作目录里的读只“允许一次”，工作目录外的改拒绝"
    );

    let bodies: Vec<&Body> = messages
        .iter()
        .filter(|m| m.author != human())
        .map(|m| &m.body)
        .collect();
    assert!(
        matches!(bodies[0], Body::Text { text, .. } if text == "我看看"),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[1], Body::ToolCall { name, call_id, .. } if name == "antigravity.read" && call_id == "c1"),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[2], Body::ToolResult { ok: true, output, .. } if output.contains("README 的内容")),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[3], Body::ToolCall { name, .. } if name == "antigravity.edit"),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[4], Body::ToolResult { ok: false, output, .. } if output.contains("被拒绝了")),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[5], Body::Text { text, .. } if text == "做完了"),
        "{bodies:?}"
    );

    // 第二轮：续接（session/load），重放的历史不记，只交新消息。
    rt.send(&"ops-1".into(), thread.clone(), human(), "再看看")
        .await
        .unwrap();
    assert!(matches!(turn_end(&mut rx).await, RuntimeEvent::TurnFinished { .. }));
    let rpc: Vec<serde_json::Value> = f
        .recorded("rpc", 2)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rpc[1]["method"], "session/load");
    assert_eq!(rpc[1]["params"]["sessionId"], "agy-s1");
    let prompt = rpc[2]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(prompt.contains("再看看") && !prompt.contains("组织规则"), "{prompt}");
    let messages = rt.store().thread_messages(&thread, None, 50).await.unwrap();
    assert!(
        !messages
            .iter()
            .any(|m| matches!(&m.body, Body::Text { text, .. } if text.contains("旧的回复"))),
        "重放的历史不记"
    );

    // 没登录：开会话回 Authentication required。
    std::fs::write(f.fake.join("noauth"), "").unwrap();
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "在吗")
        .await
        .unwrap();
    let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
        panic!("没登录应当失败")
    };
    assert!(
        error.contains("没登录") && error.contains("ip subscription login antigravity"),
        "{error}"
    );
    let probe = ip_engines::antigravity::probe_login(bin.to_str().unwrap(), &sub_dir).await;
    assert!(probe.unwrap_err().contains("没登录"));
    std::fs::remove_file(f.fake.join("noauth")).unwrap();
    assert_eq!(
        ip_engines::antigravity::probe_login(bin.to_str().unwrap(), &sub_dir).await,
        Ok(())
    );
}

/// 跑完一轮；中途每出一张高危操作卡片，按 `answers` 里的下一项选（`None` 是不选、等它超时）。返回结束事件和见到的卡片。
async fn turn_answering(
    f: &Fixture,
    rx: &mut broadcast::Receiver<RuntimeEvent>,
    answers: &[Option<u32>],
) -> (RuntimeEvent, Vec<ip_core::Approval>) {
    let mut cards = vec![];
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), rx.recv())
            .await
            .expect("等一轮结束超时")
            .unwrap();
        match &event {
            RuntimeEvent::ApprovalChanged { approval }
                if approval.is_pending()
                    && matches!(approval.subject, ip_core::ApprovalSubject::ActionApproval { .. }) =>
            {
                if let Some(Some(choice)) = answers.get(cards.len()) {
                    crate::work::resolve_approval(&f.app, &approval.id, *choice, "张三".into(), None)
                        .await
                        .unwrap();
                }
                cards.push(approval.clone());
            }
            RuntimeEvent::TurnFinished { agent_id, .. } | RuntimeEvent::TurnFailed { agent_id, .. }
                if agent_id.as_str() == "ops-1" =>
            {
                return (event, cards);
            }
            _ => {}
        }
    }
}

/// Antigravity 自己的操作也先问人（D-67，backlog E-20）：`session/request_permission` 对上 `action_approvals` 的规则时
/// 发卡片等人选，批准选“允许一次”、拒绝和超时选“拒绝”；对不上规则的照旧按权限规则直接答，不发卡片。
#[tokio::test]
async fn antigravity_permission_requests_ask_a_human() {
    let f = fixture_approving("agy", &["antigravity.execute(git push*)"], Some(2), |bin, home_root| {
        std::fs::write(
            bin,
            FAKE_AGY.replace("__DIR__", &bin.parent().unwrap().display().to_string()),
        )
        .unwrap();
        let config: ip_engines::AntigravityConfig = serde_json::from_value(serde_json::json!({
            "command": bin.display().to_string(),
            "auth": "subscription",
        }))
        .unwrap();
        let dir = home_root.parent().unwrap().join("subscriptions/antigravity");
        ip_engines::subscription::prepare(&dir, ip_engines::CliKind::Antigravity).unwrap();
        ip_engines::AntigravityEngine::new(
            config,
            ip_engines::Auth::Subscription(ip_engines::Subscription { dir, owners: vec![] }),
            home_root,
        )
    })
    .await;
    std::fs::write(f.fake.join("exec"), "").unwrap();
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let outcomes = |n: u32| -> Vec<String> {
        let v: Vec<serde_json::Value> = serde_json::from_str(&f.recorded("outcomes", n)).unwrap();
        v.iter()
            .map(|o| o["optionId"].as_str().unwrap_or("cancelled").to_string())
            .collect()
    };

    // 批准：git push 选“允许一次”，ls 没对上规则、不发卡片。
    let thread = ThreadId::new();
    rt.send(&"ops-1".into(), thread.clone(), human(), "发版").await.unwrap();
    let (end, cards) = turn_answering(&f, &mut rx, &[Some(ip_core::ACTION_APPROVE)]).await;
    assert!(matches!(end, RuntimeEvent::TurnFinished { .. }), "{end:?}");
    assert_eq!(cards.len(), 1, "只有 git push 问人");
    assert!(
        matches!(&cards[0].subject, ip_core::ApprovalSubject::ActionApproval { tool, thread_id, .. }
            if tool == "antigravity.execute" && *thread_id == thread),
        "{:?}",
        cards[0].subject
    );
    assert!(cards[0].reason.contains("git push origin main"), "{}", cards[0].reason);
    assert_eq!(outcomes(1), ["ok", "ok"]);
    let messages = rt.store().thread_messages(&thread, None, 50).await.unwrap();
    let text_at = messages
        .iter()
        .position(|m| matches!(&m.body, Body::Text { text, .. } if text == "我来发版"))
        .expect("员工的话在卡片之前写进对话");
    let call_at = messages
        .iter()
        .position(|m| matches!(&m.body, Body::ToolCall { name, .. } if name == "antigravity.execute"))
        .unwrap();
    assert!(text_at < call_at, "{messages:?}");

    // 拒绝：git push 选“拒绝”，原因记进这一轮的提醒里，ls 照常放行。
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "再发一次")
        .await
        .unwrap();
    let (end, cards) = turn_answering(&f, &mut rx, &[Some(ip_core::ACTION_DENY)]).await;
    assert!(matches!(end, RuntimeEvent::TurnFinished { .. }), "{end:?}");
    assert_eq!(cards.len(), 1);
    assert_eq!(outcomes(2), ["no", "ok"]);

    // 超时：没人选，2 秒后按拒绝结掉卡片。
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "第三次")
        .await
        .unwrap();
    let (end, cards) = turn_answering(&f, &mut rx, &[None]).await;
    assert!(matches!(end, RuntimeEvent::TurnFinished { .. }), "{end:?}");
    assert_eq!(cards.len(), 1);
    assert_eq!(outcomes(3), ["no", "ok"]);
    let card = rt.store().approval(&cards[0].id).await.unwrap().unwrap();
    assert!(
        matches!(&card.state, ip_core::ApprovalState::Resolved { choice, .. } if *choice == ip_core::ACTION_DENY),
        "{:?}",
        card.state
    );
}

/// 假的 `codex app-server`：说 app-server 的 JSON-RPC（逐行，不带 `jsonrpc` 也认），把参数、环境变量、规则文件、
/// 收到的消息记下来。每轮跑一条 `git push origin main`，先发 `item/commandExecution/requestApproval`，按回答记成
/// 执行或拒绝；消息格式照 codex-cli 0.177.4 的真实输出（2026-12-13）。
const FAKE_CODEX_APP: &str = r#"#!/usr/bin/env python3
import json, os, sys
d = "__DIR__"
n = int(open(f"{d}/calls").read()) + 1 if os.path.exists(f"{d}/calls") else 1
open(f"{d}/calls", "w").write(str(n))
open(f"{d}/args.{n}", "w").write("\n".join(sys.argv[1:]) + "\n")
open(f"{d}/env.{n}", "w").write("".join(f"{k}={v}\n" for k, v in os.environ.items()))
rules = os.path.join(os.environ.get("CODEX_HOME", ""), "rules", "ip-action-approvals.rules")
open(f"{d}/rules.{n}", "w").write(open(rules).read() if os.path.exists(rules) else "")
log = open(f"{d}/rpc.{n}", "w")
def send(m):
    sys.stdout.write(json.dumps(m, ensure_ascii=False) + "\n"); sys.stdout.flush()
def recv():
    line = sys.stdin.readline()
    if not line: sys.exit(0)
    m = json.loads(line); log.write(json.dumps(m, ensure_ascii=False) + "\n"); log.flush(); return m
def note(method, params):
    send({"method": method, "params": params})
tid = "thr-1"
while True:
    m = recv()
    method, mid, p = m.get("method"), m.get("id"), m.get("params", {})
    if method == "initialize":
        send({"id": mid, "result": {"userAgent": "fake", "codexHome": os.environ.get("CODEX_HOME"), "platformFamily": "unix", "platformOs": "linux"}})
    elif method in ("thread/start", "thread/resume"):
        # 真实订阅会话可能默认使用 auto_review，显式选择 user 才会把审批交回客户端。
        reviewer = "auto_review" if os.path.exists(f"{d}/auto-review") else p.get("approvalsReviewer", "auto_review")
        send({"id": mid, "result": {"thread": {"id": p.get("threadId", tid), "sessionId": tid},
             "approvalsReviewer": reviewer, "approvalPolicy": {"granular": {"rules": True}}}})
    elif method == "turn/start":
        turn = f"turn-{n}"
        send({"id": mid, "result": {"turn": {"id": turn, "status": "inProgress", "items": []}}})
        note("item/completed", {"threadId": tid, "turnId": turn, "item": {"type": "agentMessage", "id": "m1", "text": "我来发版"}})
        cmd = "/bin/bash -lc 'git push origin main'"
        acts = [{"type": "unknown", "command": "git push origin main"}]
        note("item/started", {"threadId": tid, "turnId": turn, "item": {"type": "commandExecution", "id": "call_1", "command": cmd, "status": "inProgress", "commandActions": acts}})
        send({"id": 900 + n, "method": "item/commandExecution/requestApproval", "params": {"kind": "command", "threadId": tid, "turnId": turn, "itemId": "call_1", "startedAtMs": 0, "reason": "`" + cmd + "` requires approval by policy", "command": cmd, "cwd": os.getcwd(), "commandActions": acts, "availableDecisions": ["accept", "cancel"]}})
        decision = recv()["result"]["decision"]
        open(f"{d}/decision.{n}", "w").write(decision)
        if decision == "accept":
            item = {"type": "commandExecution", "id": "call_1", "command": cmd, "status": "completed", "commandActions": acts, "aggregatedOutput": "Everything up-to-date\n", "exitCode": 0}
        else:
            item = {"type": "commandExecution", "id": "call_1", "command": cmd, "status": "declined", "commandActions": acts, "aggregatedOutput": None, "exitCode": None}
        note("item/completed", {"threadId": tid, "turnId": turn, "item": item})
        total = {"totalTokens": 150 * n, "inputTokens": 100 * n, "cachedInputTokens": 0, "cacheWriteInputTokens": 0, "outputTokens": 50 * n, "reasoningOutputTokens": 0}
        note("thread/tokenUsage/updated", {"threadId": tid, "turnId": turn, "tokenUsage": {"total": total, "last": total}})
        note("item/completed", {"threadId": tid, "turnId": turn, "item": {"type": "agentMessage", "id": "m2", "text": "做完了"}})
        note("turn/completed", {"threadId": tid, "turn": {"id": turn, "status": "completed", "error": None, "items": []}})
"#;

/// Codex 自己的命令也先问人（D-67，backlog E-20）：岗位写了 `codex.shell(git push*)` 时改走 `codex app-server`，
/// 规则写进员工的 `CODEX_HOME/rules`，审批策略是 granular；Codex 来要批准时发卡片，批准回 accept、拒绝和超时回 decline；
/// 用 API key 时改成从环境变量读 key 的自定义提供方；第二轮在同一个对话里续接 thread，用量按累计值做差。
#[tokio::test]
async fn codex_command_approvals_ask_a_human() {
    codex_approval_rounds(false).await;
}

#[tokio::test]
async fn codex_subscription_command_approvals_ask_a_human() {
    codex_approval_rounds(true).await;
}

async fn codex_approval_rounds(subscription: bool) {
    let f = fixture_approving(
        "codex",
        &["codex.shell(git push*)", "mcp__pay__*"],
        Some(2),
        |bin, home_root| {
            std::fs::write(
                bin,
                FAKE_CODEX_APP.replace("__DIR__", &bin.parent().unwrap().display().to_string()),
            )
            .unwrap();
            let mut settings = serde_json::json!({"command": bin.display().to_string(), "model": "codex-test"});
            if subscription {
                settings["auth"] = serde_json::json!("subscription");
            } else {
                settings["price"] = serde_json::json!({"input": 1.0, "output": 2.0});
            }
            let config: ip_engines::CodexConfig = serde_json::from_value(settings).unwrap();
            let auth = if subscription {
                let dir = home_root.parent().unwrap().join("subscriptions/codex");
                std::fs::create_dir_all(dir.join("rules")).unwrap();
                std::fs::write(dir.join("rules/owner.rules"), "untouched").unwrap();
                ip_engines::Auth::Subscription(ip_engines::Subscription { dir, owners: vec![] })
            } else {
                ip_engines::Auth::ApiKey(Some("sk-test".into()))
            };
            ip_engines::CodexEngine::asking(
                config,
                auth,
                home_root,
                ip_tools::EngineJail::None,
                &["codex.shell(git push*)".into(), "mcp__pay__*".into()],
            )
            .unwrap()
        },
    )
    .await;
    let rt = f.runtime();
    let mut rx = rt.subscribe();

    // 订阅仍然只供主人使用，外部渠道的非主人不能触发进程或审批。
    if subscription {
        let other = Author::Human {
            name: "李四".into(),
            via: Some(ip_core::Via {
                channel: "slack".into(),
                user_id: "other".into(),
            }),
        };
        rt.send(&"ops-1".into(), ThreadId::new(), other, "发版").await.unwrap();
        let RuntimeEvent::TurnFailed { error, .. } = turn_end(&mut rx).await else {
            panic!("非主人不应使用订阅")
        };
        assert!(error.contains("只能为主人本人工作"), "{error}");
        assert!(!f.fake.join("calls").exists());
    }

    // 第一轮：批准。
    let thread = ThreadId::new();
    rt.send(&"ops-1".into(), thread.clone(), human(), "发版").await.unwrap();
    let (end, cards) = turn_answering(&f, &mut rx, &[Some(ip_core::ACTION_APPROVE)]).await;
    let messages = rt.store().thread_messages(&thread, None, 50).await.unwrap();
    assert!(
        matches!(end, RuntimeEvent::TurnFinished { .. }),
        "{end:?}\n{messages:?}\nrpc: {}",
        f.recorded("rpc", 1)
    );
    assert_eq!(cards.len(), 1);
    assert!(
        matches!(&cards[0].subject, ip_core::ApprovalSubject::ActionApproval { tool, .. } if tool == "codex.shell"),
        "{:?}",
        cards[0].subject
    );
    assert!(cards[0].reason.contains("git push origin main"), "{}", cards[0].reason);
    assert_eq!(f.recorded("decision", 1), "accept");

    let args = f.recorded("args", 1);
    assert!(
        args.starts_with("app-server\n-c\napproval_policy={granular={rules=true,sandbox_approval=false"),
        "{args}"
    );
    assert!(args.contains("mcp_servers.ip.bearer_token_env_var"), "{args}");
    let env = f.recorded("env", 1);
    if subscription {
        assert!(!args.contains("model_provider"));
        assert!(!env.contains("CODEX_API_KEY="));
        let shared = f.data.join("subscriptions/codex");
        let dir = f.data.join("subscriptions/codex-approvals/6f7073");
        assert!(env.contains(&format!("CODEX_HOME={}\n", dir.display())));
        assert_eq!(
            std::fs::read_to_string(shared.join("rules/owner.rules")).unwrap(),
            "untouched"
        );
        assert!(!shared.join("rules/ip-action-approvals.rules").exists());
        assert!(dir.join("rules/ip-action-approvals.rules").is_file());
    } else {
        assert!(args.contains("model_provider=\"ip_openai\""), "{args}");
        assert!(env.contains("CODEX_API_KEY=sk-test\n"), "{env}");
    }
    assert_eq!(
        f.recorded("rules", 1),
        "# intelligent-position 按 ip.yaml 的 action_approvals 生成，每轮重写，不要手改。\nprefix_rule(pattern = [\"git\", \"push\"], decision = \"prompt\")\n"
    );
    let rpc: Vec<serde_json::Value> = f
        .recorded("rpc", 1)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rpc[0]["method"], "initialize");
    assert_eq!(rpc[1]["method"], "initialized");
    assert_eq!(rpc[2]["method"], "thread/start");
    assert_eq!(rpc[2]["params"]["approvalsReviewer"], "user");
    assert_eq!(
        (rpc[2]["params"]["sandbox"].as_str(), rpc[2]["params"]["model"].as_str()),
        (Some("workspace-write"), Some("codex-test"))
    );
    let prompt = rpc[3]["params"]["input"][0]["text"].as_str().unwrap();
    assert!(
        prompt.contains("组织规则：结论先行。") && prompt.contains("发版"),
        "{prompt}"
    );

    let bodies: Vec<&Body> = messages
        .iter()
        .filter(|m| m.author != human())
        .map(|m| &m.body)
        .collect();
    assert!(
        matches!(bodies[0], Body::Text { text, .. } if text == "我来发版"),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[1], Body::ToolCall { name, input, .. } if name == "codex.shell" && input["command"] == "git push origin main"),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[2], Body::ToolResult { ok: true, output, .. } if output.contains("up-to-date")),
        "{bodies:?}"
    );
    assert!(
        matches!(bodies[3], Body::Text { text, .. } if text == "做完了"),
        "{bodies:?}"
    );

    // 第二轮（同一对话）：续接 thread，人拒绝。
    rt.send(&"ops-1".into(), thread.clone(), human(), "再发一次")
        .await
        .unwrap();
    let (end, cards) = turn_answering(&f, &mut rx, &[Some(ip_core::ACTION_DENY)]).await;
    assert!(matches!(end, RuntimeEvent::TurnFinished { .. }), "{end:?}");
    assert_eq!(cards.len(), 1);
    assert_eq!(f.recorded("decision", 2), "decline");
    let rpc: Vec<serde_json::Value> = f
        .recorded("rpc", 2)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rpc[2]["method"], "thread/resume");
    assert_eq!(rpc[2]["params"]["approvalsReviewer"], "user");
    assert_eq!(rpc[2]["params"]["threadId"], "thr-1");
    let messages = rt.store().thread_messages(&thread, None, 50).await.unwrap();
    assert!(
        messages
            .iter()
            .any(|m| matches!(&m.body, Body::ToolResult { ok: false, output, .. } if output.contains("拒绝"))),
        "拒绝的命令记成没执行"
    );
    // 用量：Codex 报的是会话累计值，存下累计 200/100（记账只记差值，同 E-10）。
    let session = rt
        .store()
        .engine_session(&"ops-1".into(), &thread)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        session.engine,
        if subscription {
            "codex:subscription:approvals"
        } else {
            "codex:approvals"
        }
    );
    assert_eq!((session.used.prompt_tokens, session.used.completion_tokens), (200, 100));

    // 第三轮：没人选，2 秒后按拒绝。
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "第三次")
        .await
        .unwrap();
    let (end, cards) = turn_answering(&f, &mut rx, &[None]).await;
    assert!(matches!(end, RuntimeEvent::TurnFinished { .. }), "{end:?}");
    assert_eq!(cards.len(), 1);
    assert_eq!(f.recorded("decision", 3), "decline");

    // CLI 未接受人工审批设置时，连任务内容都不交给它。
    std::fs::write(f.fake.join("auto-review"), "").unwrap();
    rt.send(&"ops-1".into(), ThreadId::new(), human(), "不应送达的任务")
        .await
        .unwrap();
    let (end, cards) = turn_answering(&f, &mut rx, &[]).await;
    assert!(matches!(end, RuntimeEvent::TurnFailed { .. }), "{end:?}");
    assert!(cards.is_empty());
    let rpc = f.recorded("rpc", 4);
    assert!(rpc.contains("thread/start"));
    assert!(!rpc.contains("turn/start"));
}

/// 假的 OpenAI Responses 接口（流式）：第一次请求让模型跑 `FAKE_CMD`，带着命令结果再来时回“做完了”。
const FAKE_RESPONSES: &str = r#"import json, os, sys, http.server
cmd = sys.argv[2]
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        self.send_response(200); self.send_header("content-type", "application/json"); self.end_headers()
        self.wfile.write(b'{"data": [], "models": []}')
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        tools = [t.get("name") or t.get("type") for t in body.get("tools", [])]
        done = any(i.get("type") == "function_call_output" for i in body.get("input", []))
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
        def ev(e):
            self.wfile.write(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n".encode()); self.wfile.flush()
        ev({"type": "response.created", "response": {"id": "r"}})
        if done:
            item = {"type": "message", "id": "m", "role": "assistant", "content": [{"type": "output_text", "text": "做完了"}]}
        elif "exec_command" in tools:
            item = {"type": "function_call", "id": "f", "call_id": "call_1", "name": "exec_command", "arguments": json.dumps({"cmd": cmd})}
        else:
            item = {"type": "function_call", "id": "f", "call_id": "call_1", "name": "shell_command", "arguments": json.dumps({"command": cmd})}
        ev({"type": "response.output_item.done", "item": item})
        ev({"type": "response.completed", "response": {"id": "r", "usage": {"input_tokens": 10, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 5, "output_tokens_details": {"reasoning_tokens": 0}, "total_tokens": 15}}})
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
open(sys.argv[1], "w").write(str(srv.server_address[1]))
srv.serve_forever()
"#;

/// 真的 Codex（`IP_TEST_CODEX` 指向可执行文件，如 codex-cli 0.177.4）连假的模型接口：模型要跑 `touch approved.txt`，
/// 对上 `codex.shell(touch*)`，批准时文件建出来，拒绝时没建。要 python3，Codex 的沙箱要能用。默认不跑：
/// `IP_TEST_CODEX=$(which codex) cargo test -p ip-server real_codex -- --ignored`。2026-12-13 用 0.177.4 跑通过。
#[tokio::test]
#[ignore = "要真的 codex：设 IP_TEST_CODEX"]
async fn real_codex_command_approvals_ask_a_human() {
    real_codex_approval_rounds(false).await;
}

/// 真实 CLI 读取岗位独立目录中的规则。模型仍是本机假接口，不读取真实订阅凭据。
#[tokio::test]
#[ignore = "要真的 codex：设 IP_TEST_CODEX"]
async fn real_codex_subscription_approvals_ask_a_human() {
    real_codex_approval_rounds(true).await;
}

async fn real_codex_approval_rounds(subscription: bool) {
    let codex = std::env::var("IP_TEST_CODEX").expect("设 IP_TEST_CODEX");
    let f = fixture_approving("codex", &["codex.shell(touch*)"], Some(30), |bin, home_root| {
        std::fs::remove_file(bin).unwrap();
        std::os::unix::fs::symlink(&codex, bin).unwrap();
        let config: ip_engines::CodexConfig =
            serde_json::from_value(serde_json::json!({"command": bin.display().to_string(),
                "auth": if subscription { "subscription" } else { "api_key" }}))
            .unwrap();
        let auth = if subscription {
            ip_engines::Auth::Subscription(ip_engines::Subscription {
                dir: home_root.parent().unwrap().join("subscriptions/codex"),
                owners: vec![],
            })
        } else {
            ip_engines::Auth::ApiKey(None)
        };
        ip_engines::CodexEngine::asking(
            config,
            auth,
            home_root,
            ip_tools::EngineJail::None,
            &["codex.shell(touch*)".into()],
        )
        .unwrap()
    })
    .await;
    // 模型接口指向本机的假服务：写进员工的 CODEX_HOME（ip 不动 config.toml）。
    let port_file = f.fake.join("port");
    let script = f.fake.join("responses.py");
    std::fs::write(&script, FAKE_RESPONSES).unwrap();
    let mut server = tokio::process::Command::new("python3")
        .arg(&script)
        .arg(&port_file)
        .arg("touch approved.txt")
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let port = loop {
        if let Ok(p) = std::fs::read_to_string(&port_file)
            && !p.is_empty()
        {
            break p;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let codex_home = if subscription {
        ip_engines::subscription::codex_approval_dir(&f.data.join("subscriptions/codex"), "ops")
    } else {
        f.data.join("engines/ops-1/codex")
    };
    std::fs::create_dir_all(&codex_home).unwrap();
    std::fs::write(
        codex_home.join("config.toml"),
        format!(
            "model = \"fake-model\"\nmodel_provider = \"fake\"\n[model_providers.fake]\nname = \"fake\"\nbase_url = \"http://127.0.0.1:{port}/v1\"\nwire_api = \"responses\"\n"
        ),
    )
    .unwrap();
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    for (choice, created) in [(ip_core::ACTION_DENY, false), (ip_core::ACTION_APPROVE, true)] {
        let thread = ThreadId::new();
        rt.send(&"ops-1".into(), thread.clone(), human(), "建个文件")
            .await
            .unwrap();
        let (end, cards) = turn_answering(&f, &mut rx, &[Some(choice)]).await;
        let messages = rt.store().thread_messages(&thread, None, 50).await.unwrap();
        assert!(
            matches!(end, RuntimeEvent::TurnFinished { .. }),
            "{end:?}\n{messages:?}"
        );
        assert_eq!(cards.len(), 1, "{messages:?}");
        assert!(cards[0].reason.contains("touch approved.txt"), "{}", cards[0].reason);
        assert_eq!(f.workspace.join("approved.txt").exists(), created, "{messages:?}");
        assert!(
            messages
                .iter()
                .any(|m| matches!(&m.body, Body::Text { text, .. } if text == "做完了")),
            "{messages:?}"
        );
    }
    server.kill().await.unwrap();
}

/// 叫停（D-49）：外部引擎这一轮被停时整组进程终止，引擎起的子进程也不留下。
#[tokio::test]
async fn stopping_an_engine_turn_kills_the_whole_process_group() {
    let f = fixture(serde_json::json!({"turn_timeout_secs": 60})).await;
    f.script(1, "sleep 30 &\necho $! > \"$dir/child\"\nwait\n");
    let rt = f.runtime();
    let mut rx = rt.subscribe();
    let thread = ThreadId::new();
    rt.send(&"ops-1".into(), thread.clone(), human(), "跑个长的")
        .await
        .unwrap();
    let child = f.fake.join("child");
    let began = std::time::Instant::now();
    let pid = loop {
        if let Ok(text) = std::fs::read_to_string(&child)
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(began.elapsed() < Duration::from_secs(10), "假引擎没起来");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let outcome = rt.stop_agent(&"ops-1".into(), "张三").unwrap();
    assert_eq!(outcome.running.as_ref(), Some(&thread));
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            RuntimeEvent::TurnCancelled { thread_id, .. } => {
                assert_eq!(thread_id, thread);
                break;
            }
            RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. } => panic!("应当被叫停：{event:?}"),
            _ => {}
        }
    }
    // 子进程被整组终止（SIGKILL 是异步的，给一点时间）。
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|s| s.success())
    };
    let began = std::time::Instant::now();
    while alive() && began.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!alive(), "引擎起的 sleep 还活着");
    assert!(began.elapsed() < Duration::from_secs(5));
}
