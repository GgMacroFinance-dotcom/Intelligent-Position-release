use std::time::{Duration, Instant};

use crate::{CommandLimits, Limits, Sandbox, Toolbox};

/// CI 设置 `IP_REQUIRE_BWRAP=1`，没有可用的 bwrap 时测试失败而不是跳过。
async fn sandboxes() -> Vec<Sandbox> {
    let mut v = vec![Sandbox::None];
    match Sandbox::bubblewrap(false, &CommandLimits::default()).await {
        Ok(s) => v.push(s),
        Err(e) => {
            assert!(std::env::var("IP_REQUIRE_BWRAP").is_err(), "要求 bwrap 但不可用：{e}");
            eprintln!("跳过 bwrap 测试：{e}");
        }
    }
    v
}

fn toolbox(sb: Sandbox, limits: Limits) -> (tempfile::TempDir, Toolbox) {
    let dir = tempfile::tempdir().unwrap();
    let tb = Toolbox::new(dir.path(), sb, limits).unwrap();
    (dir, tb)
}

fn args(v: serde_json::Value) -> String {
    v.to_string()
}

#[tokio::test]
async fn shell_runs_in_workspace_with_clean_env() {
    // 测试进程自己的环境（cargo 设置了几十个变量）不能出现在工具进程里，API key 同理。
    for sb in sandboxes().await {
        let (dir, tb) = toolbox(sb.clone(), Limits::default());
        std::fs::write(dir.path().join("hello.txt"), "你好").unwrap();
        let out = tb
            .call(
                "shell",
                &args(serde_json::json!({"command": "cat hello.txt; echo; env | sort"})),
            )
            .await;
        assert!(out.ok, "{sb:?}: {}", out.output);
        assert!(out.output.starts_with("你好\n"), "{}", out.output);
        let vars: Vec<&str> = out
            .output
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, _)| k))
            .collect();
        for k in &vars {
            assert!(
                ["PATH", "HOME", "LANG", "PWD", "SHLVL", "_", "OLDPWD"].contains(k),
                "{sb:?} 泄漏环境变量 {k}"
            );
        }
        assert!(out.output.ends_with("[退出码 0]"));
    }
}

#[tokio::test]
async fn shell_reports_exit_code_and_stderr() {
    for sb in sandboxes().await {
        let (_d, tb) = toolbox(sb, Limits::default());
        let out = tb
            .call("shell", &args(serde_json::json!({"command": "echo oops >&2; exit 3"})))
            .await;
        assert!(!out.ok);
        assert_eq!(out.output, "oops\n[退出码 3]");
    }
}

#[tokio::test]
async fn shell_timeout_kills_background_children() {
    for sb in sandboxes().await {
        let (_d, tb) = toolbox(sb.clone(), Limits::default());
        let start = Instant::now();
        let out = tb
            .call(
                "shell",
                &args(serde_json::json!({"command": "sleep 30 & sleep 30", "timeout_secs": 1})),
            )
            .await;
        assert!(!out.ok);
        assert!(out.output.contains("[超时 1 秒，已终止]"), "{}", out.output);
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{sb:?} 用时 {:?}",
            start.elapsed()
        );
    }
}

#[tokio::test]
async fn shell_background_child_does_not_hold_call_open() {
    for sb in sandboxes().await {
        let (_d, tb) = toolbox(sb.clone(), Limits::default());
        let start = Instant::now();
        let out = tb
            .call(
                "shell",
                &args(serde_json::json!({"command": "sleep 30 & echo started"})),
            )
            .await;
        assert!(out.ok, "{}", out.output);
        assert!(out.output.starts_with("started\n"));
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{sb:?} 用时 {:?}",
            start.elapsed()
        );
    }
}

#[tokio::test]
async fn shell_output_is_truncated_but_drained() {
    let limits = Limits {
        max_output: 1000,
        ..Limits::default()
    };
    for sb in sandboxes().await {
        let (_d, tb) = toolbox(sb, limits.clone());
        // 输出 2 MB，远大于管道缓冲区；如果不继续读走，子进程会卡住直到超时。
        let out = tb
            .call(
                "shell",
                &args(serde_json::json!({"command": "head -c 2000000 /dev/zero | tr '\\0' 'a'", "timeout_secs": 10})),
            )
            .await;
        assert!(out.ok, "{}", out.output);
        assert!(out.output.starts_with(&"a".repeat(1000)));
        assert!(out.output.contains("省略 1999000 字节"), "{}", &out.output[1000..]);
    }
}

#[tokio::test]
async fn bwrap_isolates_filesystem_and_network() {
    let Ok(sb) = Sandbox::bubblewrap(false, &CommandLimits::default()).await else {
        assert!(std::env::var("IP_REQUIRE_BWRAP").is_err(), "要求 bwrap 但不可用");
        return;
    };
    let (_d, tb) = toolbox(sb, Limits::default());
    let out = tb
        .call("shell", &args(serde_json::json!({"command": "touch /usr/x"})))
        .await;
    assert!(!out.ok, "系统目录应只读：{}", out.output);
    let out = tb
        .call("shell", &args(serde_json::json!({"command": "ls /root /home"})))
        .await;
    assert!(
        !out.ok && out.output.matches("No such file").count() == 2,
        "宿主目录应不可见：{}",
        out.output
    );
    let out = tb
        .call(
            "shell",
            &args(serde_json::json!({"command": "tail -n +3 /proc/net/dev"})),
        )
        .await;
    let ifaces: Vec<&str> = out
        .output
        .lines()
        .filter_map(|l| l.split_once(':').map(|(k, _)| k.trim()))
        .collect();
    assert_eq!(ifaces, vec!["lo"], "{}", out.output);
    let out = tb
        .call(
            "shell",
            &args(serde_json::json!({"command": "pwd; touch made && echo ok"})),
        )
        .await;
    assert!(out.ok, "{}", out.output);
    assert!(out.output.starts_with("/workspace\nok\n"), "{}", out.output);
    assert!(tb.workspace().join("made").exists());
}

#[tokio::test]
async fn file_tools_roundtrip() {
    let (_d, tb) = toolbox(Sandbox::None, Limits::default());
    let out = tb
        .call(
            "write_file",
            &args(serde_json::json!({"path": "a/b/研报.md", "content": "# 标题\n"})),
        )
        .await;
    assert!(out.ok, "{}", out.output);
    let out = tb
        .call("read_file", &args(serde_json::json!({"path": "./a/b/研报.md"})))
        .await;
    assert_eq!(out.output, "# 标题\n");
    let out = tb.call("list_dir", "{}").await;
    assert_eq!(out.output, "a/");
    let out = tb.call("list_dir", &args(serde_json::json!({"path": "a/b"}))).await;
    assert_eq!(out.output, "研报.md");
}

/// 两种打开方式各来一份：`openat2(RESOLVE_BENEATH)`，以及不支持它的系统上的逐级 `O_NOFOLLOW`。
fn file_toolboxes() -> Vec<(tempfile::TempDir, Toolbox)> {
    let (d1, tb1) = toolbox(Sandbox::None, Limits::default());
    let (d2, tb2) = toolbox(Sandbox::None, Limits::default());
    vec![(d1, tb1), (d2, tb2.without_openat2())]
}

fn file_call(tool: &str, path: &str) -> String {
    let mut a = serde_json::json!({"path": path});
    match tool {
        "write_file" => a["content"] = "x".into(),
        "edit_file" => {
            a["old_string"] = "s".into();
            a["new_string"] = "x".into();
        }
        _ => {}
    }
    a.to_string()
}

#[tokio::test]
async fn file_tools_reject_escapes() {
    for (dir, tb) in file_toolboxes() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "s").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret"), dir.path().join("leak")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("absent"), dir.path().join("dangling")).unwrap();
        std::os::unix::fs::symlink("../", dir.path().join("up")).unwrap();

        for (tool, path) in [
            ("read_file", "/etc/passwd"),
            ("read_file", "../secret"),
            ("read_file", "a/../../secret"),
            ("read_file", "link/secret"),
            ("read_file", "leak"),
            ("read_file", "up/secret"),
            ("read_file", "/proc/self/root/etc/passwd"),
            ("write_file", "link/new"),
            ("write_file", "link/deep/new"),
            ("write_file", "leak"),
            ("write_file", "dangling"),
            ("write_file", "up/new"),
            ("edit_file", "leak"),
            ("edit_file", "link/secret"),
            ("list_dir", "link"),
            ("list_dir", "up"),
        ] {
            let out = tb.call(tool, &file_call(tool, path)).await;
            assert!(!out.ok, "{tool} {path} 应被拒绝：{}", out.output);
        }
        assert_eq!(std::fs::read_to_string(outside.path().join("secret")).unwrap(), "s");
        for name in ["new", "deep", "absent"] {
            assert!(!outside.path().join(name).exists(), "{name}");
        }
    }
}

#[tokio::test]
async fn relative_links_inside_the_workspace_still_work_with_openat2() {
    let (dir, tb) = toolbox(Sandbox::None, Limits::default());
    std::fs::create_dir_all(dir.path().join("reports/2026")).unwrap();
    std::fs::write(dir.path().join("reports/2026/r.md"), "s").unwrap();
    std::os::unix::fs::symlink("reports/2026", dir.path().join("latest")).unwrap();
    // openat2 只有 Linux 有；别的系统（macOS 的 CI 任务）上文件工具本来就逐级 O_NOFOLLOW，只测下面那一半。
    if cfg!(target_os = "linux") {
        relative_links_follow(&dir, &tb).await;
    }

    // 不支持 openat2 的系统上不跟随任何符号链接，给出说明。
    let tb = tb.without_openat2();
    let out = tb.call("read_file", &file_call("read_file", "latest/r.md")).await;
    assert!(!out.ok && out.output.contains("符号链接"), "{}", out.output);
    let out = tb.call("read_file", &file_call("read_file", "reports/2026/r.md")).await;
    assert!(out.ok, "{}", out.output);
}

async fn relative_links_follow(dir: &tempfile::TempDir, tb: &Toolbox) {
    for (tool, path) in [
        ("read_file", "latest/r.md"),
        ("edit_file", "latest/r.md"),
        ("write_file", "latest/new/w.md"),
        ("list_dir", "latest"),
    ] {
        let out = tb.call(tool, &file_call(tool, path)).await;
        assert!(out.ok, "{tool} {path}：{}", out.output);
    }
    assert_eq!(
        std::fs::read_to_string(dir.path().join("reports/2026/r.md")).unwrap(),
        "x"
    );
    assert!(dir.path().join("reports/2026/new/w.md").exists());
}

/// #66：另一个进程反复把工作目录里的子目录换成指向外部的符号链接，同时调文件工具。
/// 不管换在哪一刻，都不能读到、改到、建到外部。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn file_tools_survive_directory_swaps() {
    for (dir, tb) in file_toolboxes() {
        let ws = dir.path().to_path_buf();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("f"), "A-outside").unwrap();
        std::fs::write(outside.path().join("only-outside"), "").unwrap();
        std::fs::create_dir(ws.join("sub")).unwrap();
        std::fs::write(ws.join("sub/f"), "A-inside").unwrap();

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let racer = {
            let (ws, target, stop) = (ws.clone(), outside.path().to_path_buf(), stop.clone());
            std::thread::spawn(move || {
                let mut flips = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    // 每一步都是原子的 rename：sub 在真目录和指向外部的链接之间来回切换。
                    let _ = std::os::unix::fs::symlink(&target, ws.join(".lnk"));
                    let _ = std::fs::rename(ws.join("sub"), ws.join(".real"));
                    let _ = std::fs::rename(ws.join(".lnk"), ws.join("sub"));
                    let _ = std::fs::rename(ws.join("sub"), ws.join(".lnk"));
                    let _ = std::fs::rename(ws.join(".real"), ws.join("sub"));
                    flips += 1;
                }
                flips
            })
        };
        let deadline = Instant::now() + Duration::from_millis(600);
        let mut calls = 0;
        let edit =
            |old: &str, new: &str| args(serde_json::json!({"path": "sub/f", "old_string": old, "new_string": new}));
        while Instant::now() < deadline {
            let out = tb.call("read_file", &file_call("read_file", "sub/f")).await;
            assert!(!out.output.contains("outside"), "读到了外部文件：{}", out.output);
            tb.call(
                "write_file",
                &args(serde_json::json!({"path": "sub/w", "content": "W"})),
            )
            .await;
            tb.call(
                "write_file",
                &args(serde_json::json!({"path": "sub/d/w", "content": "W"})),
            )
            .await;
            tb.call("edit_file", &edit("A-", "B-")).await;
            tb.call("edit_file", &edit("B-", "A-")).await;
            let out = tb.call("list_dir", &args(serde_json::json!({"path": "sub"}))).await;
            assert!(!out.output.contains("only-outside"), "列到了外部目录：{}", out.output);
            calls += 1;
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let flips = racer.join().unwrap();
        assert!(calls > 10 && flips > 10, "竞态没跑起来：{calls} 次调用，{flips} 次切换");
        assert_eq!(std::fs::read_to_string(outside.path().join("f")).unwrap(), "A-outside");
        let leaked: Vec<_> = std::fs::read_dir(outside.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        let mut leaked = leaked;
        leaked.sort();
        assert_eq!(leaked, ["f", "only-outside"], "外部目录里多了东西");
    }
}

#[tokio::test]
async fn bad_calls_are_reported_to_model() {
    let (_d, tb) = toolbox(Sandbox::None, Limits::default());
    assert!(!tb.call("rm_rf", "{}").await.ok);
    let out = tb.call("shell", "{\"cmd\": \"ls\"}").await;
    assert!(!out.ok && out.output.contains("参数不合法"), "{}", out.output);
    let out = tb.call("read_file", "not json").await;
    assert!(!out.ok);
    assert_eq!(tb.specs().len(), 5);
}

#[test]
fn truncate_respects_char_boundaries() {
    let s = crate::truncate_output("汉字汉字".into(), 4, 0);
    assert_eq!(s, "汉\n[输出超过上限，省略 9 字节]");
}

#[tokio::test]
async fn edit_file_replaces_unique_text() {
    let (dir, tb) = toolbox(Sandbox::None, Limits::default());
    std::fs::write(
        dir.path().join("r.md"),
        "# 研报\nCPI 同比 0.2%\n结论：温和\n结论：温和\n",
    )
    .unwrap();
    let edit = |old: &str, new: &str, all: bool| {
        args(serde_json::json!({"path": "r.md", "old_string": old, "new_string": new, "replace_all": all}))
    };
    let out = tb.call("edit_file", &edit("0.2%", "0.3%", false)).await;
    assert!(out.ok, "{}", out.output);
    let out = tb.call("edit_file", &edit("结论：温和", "结论：回升", false)).await;
    assert!(!out.ok && out.output.contains("出现了 2 次"), "{}", out.output);
    let out = tb.call("edit_file", &edit("结论：温和", "结论：回升", true)).await;
    assert!(out.ok && out.output.contains("替换 2 处"), "{}", out.output);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("r.md")).unwrap(),
        "# 研报\nCPI 同比 0.3%\n结论：回升\n结论：回升\n"
    );
    assert!(!tb.call("edit_file", &edit("不存在", "x", false)).await.ok);
    assert!(!tb.call("edit_file", &edit("", "x", false)).await.ok);
    let escape = args(serde_json::json!({"path": "../r.md", "old_string": "a", "new_string": "b"}));
    assert!(!tb.call("edit_file", &escape).await.ok);
}

const MIB: u64 = 1024 * 1024;

/// 按给定上限起 bwrap 沙箱。CI（`IP_REQUIRE_BWRAP=1`）要求沙箱可用、每一项上限都加得上；本机没有 bwrap 时跳过。
async fn bwrap_with(limits: CommandLimits) -> Option<Sandbox> {
    let required = std::env::var("IP_REQUIRE_BWRAP").is_ok();
    match Sandbox::bubblewrap(false, &limits).await {
        Ok(sb) => {
            assert!(
                !required || sb.missing_limits().is_empty(),
                "有上限加不上：{:?}",
                sb.missing_limits()
            );
            Some(sb)
        }
        Err(e) => {
            assert!(!required, "要求 bwrap 但不可用：{e}");
            eprintln!("跳过 bwrap 测试：{e}");
            None
        }
    }
}

fn shell(cmd: &str, timeout: u64) -> String {
    args(serde_json::json!({"command": cmd, "timeout_secs": timeout}))
}

#[tokio::test]
async fn bwrap_reports_applied_limits() {
    let limits = CommandLimits {
        processes: Some(100),
        memory: Some(512 * MIB),
        file_size: Some(64 * MIB),
        tmp_size: Some(32 * MIB),
    };
    let Some(sb) = bwrap_with(limits).await else { return };
    if !sb.missing_limits().is_empty() {
        eprintln!("本机有上限加不上，只核对加上了的：{:?}", sb.missing_limits());
    }
    let observed = sb.observe_limits().await.unwrap();
    assert!(
        sb.limits().satisfied_by(&observed),
        "要求 {:?}，实际 {observed:?}",
        sb.limits()
    );
    if sb.missing_limits().is_empty() {
        assert_eq!(observed.processes, Some(100));
        assert_eq!(observed.tmp_size, Some(32 * MIB));
    }
    let (_d, tb) = toolbox(sb.clone(), Limits::default());
    if let Some(text) = sb.limits().describe() {
        assert!(
            tb.specs()[0].description.contains(&text),
            "{}",
            tb.specs()[0].description
        );
    }
}

#[tokio::test]
async fn bwrap_limits_file_size_and_tmp() {
    let limits = CommandLimits {
        file_size: Some(MIB),
        tmp_size: Some(2 * MIB),
        ..CommandLimits::NONE
    };
    let Some(sb) = bwrap_with(limits).await else { return };
    let (dir, tb) = toolbox(sb.clone(), Limits::default());
    if sb.limits().file_size.is_some() {
        // 单个文件超过 1 MiB 时写的进程被 SIGXFSZ 终止，文件停在上限。
        let out = tb.call("shell", &shell("head -c 3000000 /dev/zero > big", 10)).await;
        assert!(!out.ok, "{}", out.output);
        let len = std::fs::metadata(dir.path().join("big")).unwrap().len();
        assert_eq!(len, MIB, "文件应停在上限");
    }
    if sb.limits().tmp_size.is_some() {
        // /tmp 共 2 MiB：两个 1 MiB 以内的文件写不下 3 MB。
        let out = tb
            .call(
                "shell",
                &shell("head -c 1000000 /dev/zero > /tmp/a && head -c 1000000 /dev/zero > /tmp/b && head -c 1000000 /dev/zero > /tmp/c", 10),
            )
            .await;
        assert!(!out.ok, "{}", out.output);
        assert!(out.output.contains("No space left"), "{}", out.output);
    }
}

#[tokio::test]
async fn bwrap_limits_memory_per_process() {
    let limits = CommandLimits {
        memory: Some(64 * MIB),
        ..CommandLimits::NONE
    };
    let Some(sb) = bwrap_with(limits).await else { return };
    if sb.limits().memory.is_none() {
        return;
    }
    let (_d, tb) = toolbox(sb, Limits::default());
    // 字符串每轮翻倍：10 轮 1 KiB 放得下，28 轮 256 MiB 超过 64 MiB 的上限。
    let grow = |n: u32| {
        shell(
            &format!("awk 'BEGIN{{s=\"x\"; for(i=0;i<{n};i++) s=s s; print length(s)}}'"),
            20,
        )
    };
    let out = tb.call("shell", &grow(10)).await;
    assert!(out.ok && out.output.starts_with("1024\n"), "{}", out.output);
    let out = tb.call("shell", &grow(28)).await;
    assert!(!out.ok, "超过内存上限的命令应失败：{}", out.output);
}

/// 这个用户在整台机器上现有的进程和线程数。
fn tasks_of_current_user() -> usize {
    let real_uid = |status: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix("Uid:"))
            .and_then(|v| v.split_whitespace().next())
            .map(str::to_owned)
    };
    let Some(uid) = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| real_uid(&s))
    else {
        return 0;
    };
    let Ok(dir) = std::fs::read_dir("/proc") else { return 0 };
    dir.filter_map(|e| std::fs::read_to_string(e.ok()?.path().join("status")).ok())
        .filter(|s| real_uid(s).as_deref() == Some(uid.as_str()))
        .filter_map(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Threads:"))?
                .trim()
                .parse::<usize>()
                .ok()
        })
        .sum()
}

#[tokio::test]
async fn bwrap_limits_processes_per_command() {
    let limits = CommandLimits {
        processes: Some(16),
        ..CommandLimits::NONE
    };
    let Some(sb) = bwrap_with(limits).await else { return };
    if sb.limits().processes.is_none() {
        return;
    }
    let (_d, tb) = toolbox(sb, Limits::default());
    // 进程数按沙箱的用户命名空间计数（Linux 5.14 起），不算服务进程和这个用户的其他进程：
    // 这个用户在外面的进程超过 16 个时，命令照样能起 8 个子进程。
    let outside = tasks_of_current_user();
    eprintln!("这个用户在沙箱外有 {outside} 个进程和线程");
    let out = tb
        .call(
            "shell",
            &shell("for i in 1 2 3 4 5 6 7 8; do sleep 1 & done; wait; echo done", 20),
        )
        .await;
    assert!(
        out.ok && out.output.starts_with("done\n"),
        "外面有 {outside} 个时：{}",
        out.output
    );
    // 超过 16 个时 fork 失败。
    let out = tb
        .call(
            "shell",
            &shell("i=0; while [ $i -lt 40 ]; do sleep 5 & i=$((i+1)); done; wait", 30),
        )
        .await;
    assert!(out.output.to_lowercase().contains("fork"), "{}", out.output);
}

#[test]
fn parses_observed_limits() {
    let text = "Limit                     Soft Limit           Hard Limit           Units     \n\
                Max cpu time              unlimited            unlimited            seconds   \n\
                Max file size             1048576              1048576              bytes     \n\
                Max data size             unlimited            unlimited            bytes     \n\
                Max core file size        0                    0                    bytes     \n\
                Max processes             100                  256                  processes \n\
                Max file locks            unlimited            unlimited            locks     \n\
                \n\
                tmpfs /tmp tmpfs rw,nosuid,nodev,relatime,size=1024k,uid=1001,gid=1001,inode64 0 0\n\
                proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0\n";
    let text: String = text.lines().map(|l| l.trim_start()).collect::<Vec<_>>().join("\n");
    assert_eq!(
        crate::sandbox::parse_observed(&text),
        CommandLimits {
            processes: Some(256),
            memory: None,
            file_size: Some(MIB),
            tmp_size: Some(MIB),
        }
    );
    let no_size = "tmpfs /tmp tmpfs rw,nosuid,nodev,relatime 0 0\n";
    assert_eq!(crate::sandbox::parse_observed(no_size), CommandLimits::NONE);

    // 没设的项不比：沙箱沿用服务自己的进程数上限。
    let wanted = CommandLimits {
        processes: None,
        ..CommandLimits::default()
    };
    let observed = CommandLimits {
        processes: Some(63432),
        ..CommandLimits::default()
    };
    assert!(wanted.satisfied_by(&observed));
    assert!(!CommandLimits::default().satisfied_by(&observed));
}

#[test]
fn describes_limits() {
    assert_eq!(
        CommandLimits::default().describe().unwrap(),
        "最多 256 个进程，每个进程 1024 MiB 内存，单个文件 1024 MiB，/tmp 共 256 MiB"
    );
    assert_eq!(CommandLimits::NONE.describe(), None);
    assert_eq!(Sandbox::None.limits(), CommandLimits::NONE);
    let (_d, tb) = toolbox(Sandbox::None, Limits::default());
    assert!(!tb.specs()[0].description.contains("资源上限"));
}

// ---- 外部引擎的外层沙箱（D-73） ----

/// 起外层沙箱。CI（`IP_REQUIRE_BWRAP=1`）要求外层可用、里面能再起 bwrap；本机没有可用的 bwrap 时跳过。
async fn jail_with(hidden: Vec<std::path::PathBuf>) -> Option<crate::EngineJail> {
    let required = std::env::var("IP_REQUIRE_BWRAP").is_ok();
    match crate::EngineJail::bubblewrap(hidden, Vec::new()).await {
        Ok(j) => {
            assert!(
                !required || j.nested_problem().is_none(),
                "外层里起不来 bwrap：{:?}",
                j.nested_problem()
            );
            Some(j)
        }
        Err(e) => {
            assert!(!required, "要求 bwrap 但不可用：{e}");
            eprintln!("跳过外层沙箱测试：{e}");
            None
        }
    }
}

async fn jail_sh(
    jail: &crate::EngineJail,
    ws: &std::path::Path,
    writable: &[&std::path::Path],
    script: &str,
) -> (bool, String) {
    let mut cmd = jail.command("sh", ws, writable);
    cmd.args(["-c", script])
        .env("SECRET_FROM_ENGINE", "passed")
        .stdin(std::process::Stdio::null());
    let out = cmd.output().await.unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[tokio::test]
async fn engine_jail_confines_writes_and_hides_data_dir() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let ws = data.join("workspaces/a1");
    let home = data.join("engines/a1");
    let other = data.join("workspaces/a2");
    for d in [&ws, &home, &other] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(other.join("secret.txt"), "别的员工的文件").unwrap();
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let Some(jail) = jail_with(vec![data.clone()]).await else {
        return;
    };

    // 工作目录和给了的目录能写，环境变量照样传进去，当前目录是工作目录。
    let (ok, text) = jail_sh(
        &jail,
        &ws,
        &[&home],
        &format!(
            "echo hi > f && echo x > {}/g && pwd && echo $SECRET_FROM_ENGINE",
            home.display()
        ),
    )
    .await;
    assert!(ok, "{text}");
    assert!(text.contains("passed"), "{text}");
    assert!(
        text.contains(&std::fs::canonicalize(&ws).unwrap().display().to_string()),
        "{text}"
    );
    assert!(ws.join("f").is_file() && home.join("g").is_file());

    // 数据目录里别的员工的东西看不到。
    let (ok, text) = jail_sh(&jail, &ws, &[], &format!("cat {}/secret.txt", other.display())).await;
    assert!(!ok, "不该读到：{text}");
    // 别处只读。
    let (ok, text) = jail_sh(&jail, &ws, &[], &format!("echo x > {}/h", outside.display())).await;
    assert!(!ok && !outside.join("h").exists(), "不该写成：{text}");
    // 没给的引擎目录也写不了（被藏起来了）。
    let (ok, _) = jail_sh(&jail, &ws, &[], &format!("echo x > {}/i", home.display())).await;
    assert!(!ok && !home.join("i").exists());
}

#[tokio::test]
async fn engine_jail_keeps_program_installed_under_hidden_dir() {
    // 引擎装在被藏起来的目录下（比如 ~/.local/bin）时，安装目录要只读挂回来。
    let root = tempfile::tempdir().unwrap();
    let prefix = root.path().join("home/u/.local");
    std::fs::create_dir_all(prefix.join("bin")).unwrap();
    std::fs::create_dir_all(prefix.join("lib/engine")).unwrap();
    std::fs::write(prefix.join("lib/engine/version"), "1.2.3").unwrap();
    let bin = prefix.join("bin/fake-engine");
    std::fs::write(
        &bin,
        "#!/bin/sh\ncat \"$(dirname \"$0\")/../lib/engine/version\"; echo \" $*\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ws = root.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let Some(jail) = jail_with(vec![root.path().join("home")]).await else {
        return;
    };
    let mut cmd = jail.command(&bin.display().to_string(), &ws, &[]);
    cmd.args(["--version"]).stdin(std::process::Stdio::null());
    let out = cmd.output().await.unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(text.trim(), "1.2.3 --version");
}

#[test]
fn engine_jail_args_order() {
    let root = tempfile::tempdir().unwrap();
    let hidden = root.path().join("data");
    let ws = hidden.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let ws = std::fs::canonicalize(&ws).unwrap();
    let hidden = std::fs::canonicalize(&hidden).unwrap();
    let file = root.path().join(".env");
    std::fs::write(&file, "K=V").unwrap();
    let file = std::fs::canonicalize(&file).unwrap();
    let a = crate::jail::bwrap_args(&[hidden.clone(), file.clone()], &[], "true", &ws, &[]).join(" ");
    let tmpfs = a.find(&format!("--tmpfs {}", hidden.display())).unwrap();
    let bind = a.find(&format!("--bind {0} {0}", ws.display())).unwrap();
    assert!(tmpfs < bind, "先藏再挂回：{a}");
    assert!(a.contains(&format!("--ro-bind /dev/null {}", file.display())), "{a}");
    assert!(
        a.starts_with("--ro-bind / / --proc /proc --dev /dev --tmpfs /tmp"),
        "{a}"
    );
    assert!(
        a.ends_with("--unshare-all --share-net --die-with-parent --new-session --"),
        "{a}"
    );
}

#[test]
fn engine_jail_default_hidden_skips_system_dirs() {
    let h = crate::EngineJail::default_hidden(
        std::path::Path::new("/srv/ip/data"),
        Some(std::path::Path::new("/")),
        Some(std::path::Path::new("/home/ip")),
    );
    assert!(h.contains(&"/srv/ip/data".into()) && h.contains(&"/home/ip".into()));
    assert!(!h.contains(&"/".into()), "根目录不能藏");
    let none = crate::EngineJail::None;
    assert!(!none.is_isolated() && none.nested_problem().is_none());
}

#[test]
fn reads_shebang_interpreter() {
    let d = tempfile::tempdir().unwrap();
    let cases = [
        ("#!/usr/bin/env node\n", Some("node")),
        ("#!/usr/bin/env -S node --flag\n", Some("node")),
        ("#!/opt/py/bin/python3 -u\n", Some("/opt/py/bin/python3")),
        ("\x7fELF", None),
    ];
    for (i, (text, want)) in cases.iter().enumerate() {
        let p = d.path().join(format!("s{i}"));
        std::fs::write(&p, text).unwrap();
        assert_eq!(crate::jail::shebang(&p).as_deref(), *want, "{text:?}");
    }
}

// ---- macOS 的 Seatbelt 沙箱（D-73） ----

#[test]
fn seatbelt_profile_shape() {
    let p = crate::sandbox::seatbelt_profile(false, 2);
    assert!(p.starts_with("(version 1)\n(allow default)\n(deny file-write*)"), "{p}");
    assert!(p.contains("(subpath (param \"HIDDEN_0\"))") && p.contains("(subpath (param \"HIDDEN_1\"))"));
    assert!(p.trim_end().ends_with("(deny network*)"));
    // 括号成对。
    assert_eq!(p.matches('(').count(), p.matches(')').count(), "{p}");
    assert!(!crate::sandbox::seatbelt_profile(true, 0).contains("network"));
}

/// macOS 上真的跑 sandbox-exec。CI 的 macOS 任务设 `IP_REQUIRE_SEATBELT=1`。
#[cfg(target_os = "macos")]
#[tokio::test]
async fn seatbelt_confines_shell() {
    let root = tempfile::tempdir().unwrap();
    let hidden = root.path().join("data");
    let ws = hidden.join("ws");
    let other = hidden.join("other");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("secret.txt"), "别的员工的文件").unwrap();
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let sb = match Sandbox::seatbelt(false, &CommandLimits::NONE, vec![hidden.clone()]).await {
        Ok(sb) => sb,
        Err(e) => {
            assert!(
                std::env::var("IP_REQUIRE_SEATBELT").is_err(),
                "要求 Seatbelt 但不可用：{e}"
            );
            eprintln!("跳过 Seatbelt 测试：{e}");
            return;
        }
    };
    assert!(sb.is_isolated());
    let tb = Toolbox::new(&ws, sb, Limits::default()).unwrap();
    let run = |cmd: String| {
        let tb = &tb;
        async move { tb.call("shell", &shell(&cmd, 20)).await }
    };
    let out = run("echo hi > f && cat f && ls /usr/bin > /dev/null".into()).await;
    assert!(out.ok, "{}", out.output);
    let out = run(format!("cat {}/secret.txt", other.display())).await;
    assert!(!out.ok, "不该读到：{}", out.output);
    let out = run(format!("echo x > {}/h", outside.display())).await;
    assert!(!out.ok && !outside.join("h").exists(), "不该写成：{}", out.output);
    let out = run("ls /Users".into()).await;
    assert!(!out.ok, "/Users 的内容看不到：{}", out.output);
    let out = run("curl -sS -m 5 https://example.com > /dev/null".into()).await;
    assert!(!out.ok, "默认断网：{}", out.output);
    let out = run("open -a Calculator".into()).await;
    assert!(!out.ok, "不能拉起沙箱外的程序：{}", out.output);
}
