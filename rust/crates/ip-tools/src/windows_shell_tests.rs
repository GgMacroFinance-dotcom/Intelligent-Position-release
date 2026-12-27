//! Windows 上的 `shell`：用真的 PowerShell 5.1。

use std::path::Path;
use std::time::{Duration, Instant};

use crate::{Limits, Sandbox, ToolOutput, Toolbox};

fn toolbox() -> (tempfile::TempDir, Toolbox) {
    let dir = tempfile::tempdir().unwrap();
    let tb = Toolbox::new(dir.path(), Sandbox::None, Limits::default())
        .unwrap()
        .allow_unisolated_shell();
    (dir, tb)
}

async fn sh(tb: &Toolbox, command: &str, timeout: u64) -> ToolOutput {
    let args = serde_json::json!({"command": command, "timeout_secs": timeout}).to_string();
    tb.call("shell", &args).await
}

/// 后台起一个子进程，每 50 毫秒往 `beat` 里加一行。子进程是另一个 PowerShell，也要自己先载入模块，
/// 否则第一次 `Add-Content` 可能要十几秒（见 `powershell::PRELUDE`）。
/// 等到真的写进字才算起来了：文件先建好、后写字，刚建好就结束会留下空文件。
const HEARTBEAT: &str = r#"Start-Process powershell.exe -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', 'Import-Module Microsoft.PowerShell.Management, Microsoft.PowerShell.Utility; while (1) { Add-Content beat x; Start-Sleep -Milliseconds 50 }'; while (-not ((Test-Path beat) -and (Get-Item beat).Length)) { Start-Sleep -Milliseconds 50 }"#;

/// 后台子进程确实跑起来过，而且已经不在写了。
async fn assert_beat_stopped(dir: &Path) {
    let size = || std::fs::metadata(dir.join("beat")).unwrap().len();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = size();
    assert!(before > 0);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(size(), before, "后台子进程还活着");
}

#[tokio::test]
async fn refused_unless_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let tb = Toolbox::new(dir.path(), Sandbox::None, Limits::default()).unwrap();
    assert!(tb.specs().iter().all(|s| s.name != "shell"));
    let out = sh(&tb, "Set-Content made x", 60).await;
    assert!(!out.ok && out.output.contains("一律不执行"), "{}", out.output);
    assert!(!dir.path().join("made").exists());

    let tb = tb.allow_unisolated_shell();
    assert!(
        tb.specs()
            .iter()
            .any(|s| s.name == "shell" && s.description.contains("PowerShell"))
    );
}

#[tokio::test]
async fn runs_in_workspace_with_utf8_and_clean_env() {
    let (dir, tb) = toolbox();
    let out = sh(&tb, r#"Write-Output "同比 0.2%"; (Get-Location).Path"#, 60).await;
    let cwd = std::fs::canonicalize(dir.path()).unwrap();
    let cwd = cwd.to_str().unwrap().trim_start_matches(r"\\?\");
    assert_eq!(
        out.output.replace("\r\n", "\n"),
        format!("同比 0.2%\n{cwd}\n[退出码 0]")
    );

    // 命令写的文件，文件工具读得了；反过来也一样。
    assert!(sh(&tb, "echo 数据已下载 > data.txt", 60).await.ok);
    let out = tb.call("read_file", r#"{"path": "data.txt"}"#).await;
    assert!(out.ok && out.output.contains("数据已下载"), "{}", out.output);
    assert!(
        tb.call("write_file", r#"{"path": "reports/r.md", "content": "结论：温和"}"#)
            .await
            .ok
    );
    let out = sh(&tb, r"Get-Content reports\r.md", 60).await;
    assert!(out.output.starts_with("结论：温和"), "{}", out.output);

    // cargo 给测试进程设了几十个变量，一个都不能带过去；API key 同理。
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let out = sh(&tb, "(Get-ChildItem env:).Name", 60).await;
    assert!(out.ok && !out.output.contains("CARGO"), "{}", out.output);
}

#[tokio::test]
async fn reports_exit_codes_and_errors() {
    let (_dir, tb) = toolbox();
    for (command, code, text) in [
        ("exit 3", 3, ""),
        ("cmd /c exit 7", 7, ""),
        ("cmd /c exit 7; Write-Output 好", 0, "好"),
        ("Get-Item 不存在的文件", 1, "不存在的文件"),
        ("throw '坏了'", 1, "坏了"),
        ("if (", 1, ""),
        (r#"Write-Output 'a "b" c' # 注释"#, 0, r#"a "b" c"#),
        ("Write-Output 一\nWrite-Output 二", 0, "二"),
    ] {
        let out = sh(&tb, command, 60).await;
        assert_eq!(out.ok, code == 0, "{command}：{}", out.output);
        assert!(
            out.output.ends_with(&format!("[退出码 {code}]")),
            "{command}：{}",
            out.output
        );
        assert!(out.output.contains(text), "{command}：{}", out.output);
        assert!(!out.output.contains("CLIXML"), "{command}：{}", out.output);
    }
}

#[tokio::test]
async fn timeout_kills_the_whole_tree() {
    let (dir, tb) = toolbox();
    let started = Instant::now();
    let out = sh(&tb, &format!("{HEARTBEAT}; Start-Sleep 60"), 10).await;
    assert!(!out.ok && out.output.contains("超时 10 秒"), "{}", out.output);
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_beat_stopped(dir.path()).await;
}

#[tokio::test]
async fn background_children_end_with_the_command() {
    let (dir, tb) = toolbox();
    let started = Instant::now();
    let out = sh(&tb, HEARTBEAT, 60).await;
    assert!(out.ok, "{}", out.output);
    assert!(started.elapsed() < Duration::from_secs(40), "被后台子进程拖住了");
    assert_beat_stopped(dir.path()).await;
}

/// 这一轮被叫停时整个 future 被丢掉，进程树也要跟着结束。
#[tokio::test]
async fn dropping_the_call_kills_the_whole_tree() {
    let (dir, tb) = toolbox();
    let command = format!("{HEARTBEAT}; Start-Sleep 60");
    let call = sh(&tb, &command, 60);
    let beat = dir.path().join("beat");
    let started = async {
        while !std::fs::metadata(&beat).is_ok_and(|m| m.len() > 0) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        out = call => panic!("不该先结束：{}", out.output),
        () = started => {}
    }
    assert_beat_stopped(dir.path()).await;
}
