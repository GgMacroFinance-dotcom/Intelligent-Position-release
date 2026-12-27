//! 桌面版 shell 的硬规则（`docs/ip/desktop.md` 6.2）：没有隔离时每条都问，有隔离时高危的才问；配置关不掉。
//! 都用假模型。有隔离那一半要可用的 bubblewrap（CI 有，本机没有时跳过）。

use std::time::Duration;

use ip_core::{ACTION_APPROVE, ACTION_DENY, Author, ThreadId};
use ip_models::{ScriptedTurn, ToolCall};
use ip_tools::{CommandLimits, Limits, Sandbox, Toolbox};
use serde_json::json;

use crate::RuntimeConfig;
use crate::action_approval::Decision;
use crate::action_approval_tests::{choose, config, fixture, next_card, shell, tool_result, until_turn_end};
use crate::shell_guard::MAX_COMMAND_CHARS;

/// 岗位没有任何规则，只开了硬规则。
fn guarded() -> RuntimeConfig {
    RuntimeConfig {
        shell_guard: true,
        ..config(&[], None)
    }
}

#[tokio::test]
async fn every_command_asks_without_isolation() {
    let f = fixture(
        vec![
            shell("echo 好 > a.txt"),
            shell("echo 坏 > b.txt"),
            ScriptedTurn::Text("一条批了，一条没批".into()),
        ],
        guarded(),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    f.runtime
        .send(&"o1".into(), ThreadId::new(), Author::human("张三"), "做")
        .await
        .unwrap();

    let card = next_card(&mut rx).await;
    assert!(card.reason.contains("没有隔离"), "{}", card.reason);
    assert!(card.reason.contains("能读写你的全部文件"), "{}", card.reason);
    let workspace = std::fs::canonicalize(f.workspace.path()).unwrap();
    assert!(card.reason.contains(workspace.to_str().unwrap()), "{}", card.reason);
    assert!(card.reason.ends_with("\necho 好 > a.txt"), "{}", card.reason);
    assert!(!f.workspace.path().join("a.txt").exists(), "没批以前不执行");
    choose(&f.runtime, &card, ACTION_APPROVE).await;

    let card = next_card(&mut rx).await;
    choose(&f.runtime, &card, ACTION_DENY).await;
    until_turn_end(&mut rx).await;
    assert!(f.workspace.path().join("a.txt").exists());
    assert!(!f.workspace.path().join("b.txt").exists());
}

/// 长命令整条放在卡片上；长到人看不完的不问也不执行。
#[tokio::test]
async fn long_commands_are_shown_whole_or_refused() {
    let long = format!("echo {} > long.txt; echo 末尾", "x".repeat(5_000));
    let too_long = format!("echo {} > huge.txt", "x".repeat(MAX_COMMAND_CHARS));
    let f = fixture(
        vec![shell(&too_long), shell(&long), ScriptedTurn::Text("好".into())],
        guarded(),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"o1".into(), thread.clone(), Author::human("张三"), "做")
        .await
        .unwrap();
    // 第一张卡片就是第二条命令：太长的那条没问。
    let card = next_card(&mut rx).await;
    assert!(card.reason.ends_with(&long));
    choose(&f.runtime, &card, ACTION_DENY).await;
    until_turn_end(&mut rx).await;
    let (ok, output) = tool_result(&f.runtime, &thread).await;
    assert!(!ok && output.contains("人没法看完"), "{output}");
    assert!(!f.workspace.path().join("huge.txt").exists());
}

/// 参数读不出命令时不问也不执行。
#[tokio::test]
async fn unreadable_arguments_never_run() {
    let call = |arguments: &str| {
        ScriptedTurn::ToolCalls(vec![ToolCall {
            id: "c1".into(),
            name: "shell".into(),
            arguments: arguments.into(),
        }])
    };
    let f = fixture(
        vec![call(r#"{"cmd":"echo x > x.txt"}"#), ScriptedTurn::Text("好".into())],
        guarded(),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"o1".into(), thread.clone(), Author::human("张三"), "做")
        .await
        .unwrap();
    until_turn_end(&mut rx).await;
    assert!(!tool_result(&f.runtime, &thread).await.0);
    assert!(!f.workspace.path().join("x.txt").exists());
}

/// 退出时不再等人：正在等的那条不执行，卡片结掉，这一轮接着收尾。
#[tokio::test]
async fn stops_asking_when_the_program_exits() {
    let f = fixture(
        vec![
            shell("echo x > a.txt"),
            shell("echo y > b.txt"),
            ScriptedTurn::Text("没做成".into()),
        ],
        guarded(),
    )
    .await;
    let mut rx = f.runtime.subscribe();
    let thread = ThreadId::new();
    f.runtime
        .send(&"o1".into(), thread.clone(), Author::human("张三"), "做")
        .await
        .unwrap();
    let card = next_card(&mut rx).await;
    f.runtime.stop_asking().await;
    tokio::time::timeout(Duration::from_secs(10), f.runtime.shutdown())
        .await
        .expect("不该再等人");
    let (ok, output) = tool_result(&f.runtime, &thread).await;
    assert!(!ok && output.contains("正在退出"), "{output}");
    assert!(!f.workspace.path().join("a.txt").exists());
    assert!(!f.workspace.path().join("b.txt").exists());
    let card = f.runtime.store().approval(&card.id).await.unwrap().unwrap();
    assert!(!card.is_pending());
}

/// 有隔离时只问高危的，和配置里另外写了的。
#[tokio::test]
async fn isolated_commands_ask_only_when_risky() {
    let Ok(sandbox) = Sandbox::bubblewrap(false, &CommandLimits::default()).await else {
        assert!(std::env::var("IP_REQUIRE_BWRAP").is_err(), "要求 bwrap 但不可用");
        return;
    };
    let f = fixture(
        vec![],
        RuntimeConfig {
            shell_guard: true,
            ..config(&["shell(make deploy*)"], Some(1))
        },
    )
    .await;
    let toolbox = Toolbox::new(f.workspace.path(), sandbox, Limits::default()).unwrap();
    let me = f.runtime.agents().remove(0);
    let check = async |command: &str| {
        let decision = f
            .runtime
            .shared
            .check_shell(&me, &ThreadId::new(), &toolbox, &json!({ "command": command }))
            .await;
        // 没人选，1 秒后按拒绝处理：拒绝就是问过了。
        matches!(decision, Decision::Denied { .. })
    };
    assert!(!check("ls -la").await);
    assert!(check("rm -rf data").await);
    assert!(check("make deploy").await);
}
