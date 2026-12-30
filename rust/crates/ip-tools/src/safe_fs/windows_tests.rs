//! 文件工具边界的攻击测试，只在 Windows 上跑。大多经 `Toolbox` 调真正的工具，和员工用的是同一条路。
//!
//! junction 不要特权，直接用 `FSCTL_SET_REPARSE_POINT` 建；符号链接要管理员或开发者模式，
//! CI 设置 `IP_REQUIRE_SYMLINK=1`，建不了时测试失败而不是跳过。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{Access, OpenError, create_dirs, junction, list, nt, open_dir, open_file, open_root};
use crate::{Limits, Sandbox, Toolbox};

fn toolbox() -> (tempfile::TempDir, Toolbox) {
    let dir = tempfile::tempdir().unwrap();
    let tb = Toolbox::new(dir.path(), Sandbox::None, Limits::default()).unwrap();
    (dir, tb)
}

/// 工作目录外的一个目录，里面有 `secret`（内容 `s`）。
fn outside() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secret"), "s").unwrap();
    dir
}

/// 外面的目录一点没变：没有多出东西，`secret` 没被改。
fn assert_untouched(outside: &Path) {
    let names: Vec<_> = std::fs::read_dir(outside)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["secret"]);
    assert_eq!(std::fs::read_to_string(outside.join("secret")).unwrap(), "s");
}

fn call_args(tool: &str, path: &str) -> String {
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

const TOOLS: [&str; 4] = ["read_file", "write_file", "edit_file", "list_dir"];

async fn assert_rejected(tb: &Toolbox, path: &str, why: &str) {
    for tool in TOOLS {
        let out = tb.call(tool, &call_args(tool, path)).await;
        assert!(!out.ok, "{tool} {path} 应被拒绝：{}", out.output);
        assert!(out.output.contains(why), "{tool} {path} 应说明“{why}”：{}", out.output);
    }
}

#[tokio::test]
async fn rejects_absolute_and_special_paths() {
    let (dir, tb) = toolbox();
    let outside = outside();
    std::fs::write(dir.path().join("f.txt"), "s").unwrap();
    let abs = outside.path().join("secret").display().to_string();
    for path in [
        abs.as_str(),
        r"C:\Windows\win.ini",
        "C:/Windows/win.ini",
        r"C:win.ini",
        "C:",
        r"\Windows\win.ini",
        "/Windows/win.ini",
        r"\\localhost\C$\Windows\win.ini",
        "//localhost/C$/Windows/win.ini",
        r"\\?\C:\Windows\win.ini",
        r"\\.\C:\Windows\win.ini",
        r"\\.\PhysicalDrive0",
        r"\\.\pipe\x",
        r"\??\C:\Windows\win.ini",
        // 单个字母加冒号按盘符算。
        "f:x",
    ] {
        assert_rejected(&tb, path, "必须相对于工作目录").await;
    }
    for path in [r"..\secret", "../secret", r"a\..\..\secret", r"a/..\../secret", ".."] {
        assert_rejected(&tb, path, "..").await;
    }
    for path in [
        "f.txt:evil",
        "f.txt::$DATA",
        "new.txt:evil",
        "sub:evil:$DATA/x",
        "CON",
        "con.txt",
        "NUL",
        "sub/nul",
        "NUL/x",
        "COM1",
        "LPT9.md",
        "CONOUT$",
        "f.txt.",
        "f.txt ",
        "sub./x",
        "a*b",
        "a?b",
        "a|b",
        "a\u{1}b",
    ] {
        assert_rejected(&tb, path, "不能用这个文件名").await;
    }
    // 什么都没建出来，原文件没变，也没有多出数据流。
    assert_eq!(tb.call("list_dir", "{}").await.output, "f.txt");
    assert_eq!(std::fs::read_to_string(dir.path().join("f.txt")).unwrap(), "s");
    assert!(std::fs::read(dir.path().join("f.txt:evil")).is_err());
    assert_untouched(outside.path());
}

#[tokio::test]
async fn both_separators_and_any_case_work() {
    let (dir, tb) = toolbox();
    assert!(tb.call("write_file", &call_args("write_file", r"a\b/研报.md")).await.ok);
    assert_eq!(
        tb.call("read_file", &call_args("read_file", r"A/B\研报.MD"))
            .await
            .output,
        "x"
    );
    assert_eq!(std::fs::read_to_string(dir.path().join(r"a\b\研报.md")).unwrap(), "x");
}

#[tokio::test]
async fn rejects_junctions() {
    let (dir, tb) = toolbox();
    let outside = outside();
    let ws = dir.path();
    junction::create(&ws.join("link"), outside.path());
    junction::create(&ws.join("dangling"), &outside.path().join("absent"));
    junction::create(&ws.join("up"), ws.parent().unwrap());
    std::fs::create_dir(ws.join("inside")).unwrap();
    std::fs::write(ws.join(r"inside\secret"), "s").unwrap();
    junction::create(&ws.join("loop"), &ws.join("inside"));
    // 对照：按路径打开确实会跟到外面去，说明 junction 建对了。
    assert_eq!(std::fs::read_to_string(ws.join(r"link\secret")).unwrap(), "s");

    for path in [
        "link",
        "link/secret",
        r"link\secret",
        "LINK/secret",
        "link/new",
        "link/deep/new",
        "dangling",
        "dangling/new",
        "up",
        "up/new",
        // 指向里面的也不跟，和 Unix 逐级打开一样。
        "loop",
        "loop/secret",
    ] {
        assert_rejected(&tb, path, "符号链接").await;
    }
    // 列目录时链接不当目录。
    assert_eq!(
        tb.call("list_dir", "{}").await.output,
        "dangling\ninside/\nlink\nloop\nup"
    );
    assert_untouched(outside.path());
}

#[tokio::test]
async fn rejects_symlinks() {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let (dir, tb) = toolbox();
    let outside = outside();
    let ws = dir.path();
    if let Err(e) = symlink_dir(outside.path(), ws.join("link")) {
        assert!(std::env::var("IP_REQUIRE_SYMLINK").is_err(), "要求能建符号链接：{e}");
        eprintln!("跳过符号链接测试：{e}");
        return;
    }
    symlink_file(outside.path().join("secret"), ws.join("leak")).unwrap();
    symlink_file(outside.path().join("absent"), ws.join("dangling")).unwrap();
    symlink_dir(r"..\", ws.join("up")).unwrap();
    std::fs::write(ws.join("f"), "s").unwrap();
    symlink_file("f", ws.join("inner")).unwrap();
    assert_eq!(std::fs::read_to_string(ws.join("leak")).unwrap(), "s");
    for path in [
        "link",
        "link/secret",
        "link/deep/new",
        "leak",
        "leak/x",
        "dangling",
        "up",
        "up/new",
        "inner",
    ] {
        assert_rejected(&tb, path, "符号链接").await;
    }
    // 写入被拒绝时链接本身也没被清空或换掉。
    assert_eq!(
        std::fs::read_link(ws.join("leak")).unwrap(),
        outside.path().join("secret")
    );
    assert_untouched(outside.path());
}

/// 打开并检查过的目录被**原地**改成 junction（同一个对象，不是换了名字）：从旧句柄往下开不能跟过去。
#[test]
fn held_handles_do_not_follow_in_place_junctions() {
    let outside = outside();
    let assert_not_outside = |result: Result<std::fs::File, OpenError>, what: &str| {
        assert!(result.is_err(), "{what} 打开了外面的文件");
    };

    // 工作目录自己被改。
    let ws = tempfile::tempdir().unwrap();
    let root = open_root(ws.path(), true).unwrap();
    junction::set(ws.path(), outside.path());
    assert_eq!(std::fs::read_to_string(ws.path().join("secret")).unwrap(), "s");
    assert_not_outside(open_file(&root, Path::new("secret"), Access::Read), "read");
    assert_not_outside(open_file(&root, Path::new("secret"), Access::Edit), "edit");
    // 这两步成不成都行，只要没落到外面。
    let _ = open_file(&root, Path::new("new"), Access::Replace);
    let _ = create_dirs(&root, Path::new("deep/er"));
    if let Ok(l) = list(&root, Path::new(""), 10) {
        assert!(l.entries.iter().all(|(n, _)| n != "secret"), "列到了外部目录");
    }
    assert_untouched(outside.path());
    junction::clear(ws.path());

    // 中间一级被改。
    let ws = tempfile::tempdir().unwrap();
    std::fs::create_dir(ws.path().join("sub")).unwrap();
    let root = open_root(ws.path(), true).unwrap();
    let sub = open_dir(&root.dir, "sub").unwrap();
    junction::set(&ws.path().join("sub"), outside.path());
    assert_not_outside(
        super::open_one(&sub, "secret", super::DIR_ACCESS, super::FILE_OPEN, 0),
        "sub",
    );
    let _ = nt::create_relative(&sub, "new", super::DIR_ACCESS, super::FILE_OPEN_IF, 0);
    assert_untouched(outside.path());
}

/// 一边反复把 `sub` 换成指向外部的 junction，一边调文件工具。`flip` 换过去再换回来，要一直试到成功。
/// 不管换在哪一刻，都不能读到、改到、建到外部；而且两种状态都要真的碰上过，否则等于没测。
async fn race(tb: &Toolbox, outside: &Path, flip: impl Fn(&AtomicBool) + Send + 'static) {
    let stop = Arc::new(AtomicBool::new(false));
    let flips = Arc::new(AtomicU64::new(0));
    let racer = {
        let stop = stop.clone();
        let flips = flips.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                flip(&stop);
                flips.fetch_add(1, Ordering::Relaxed);
            }
        })
    };
    let (mut refused, mut opened) = (0u64, 0u64);
    let started = Instant::now();
    // 保留原来的 3 秒采样窗口。慢磁盘上样本不足时最多等到 15 秒，超时仍按同一门槛判定。
    let enough = |flips, refused, opened| flips > 10 && refused > 10 && opened > 10;
    while started.elapsed() < Duration::from_secs(15) {
        if started.elapsed() >= Duration::from_secs(3) && enough(flips.load(Ordering::Relaxed), refused, opened) {
            break;
        }
        for (tool, path) in [
            ("read_file", "sub/secret"),
            ("edit_file", "sub/secret"),
            ("write_file", "sub/w"),
            ("write_file", "sub/d/w"),
            ("list_dir", "sub"),
        ] {
            let out = tb.call(tool, &call_args(tool, path)).await;
            if out.output.contains("符号链接") {
                refused += 1;
            } else if out.ok {
                opened += 1;
                assert!(tool != "read_file" || out.output != "s", "读到了外部文件");
                assert!(!out.output.contains("secret"), "碰到了外部目录：{}", out.output);
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    racer.join().unwrap();
    let flips = flips.load(Ordering::Relaxed);
    println!("切换 {flips} 次，拒绝 {refused} 次，正常打开 {opened} 次");
    assert!(
        enough(flips, refused, opened),
        "竞态没跑起来：切换 {flips} 次，拒绝 {refused} 次，正常打开 {opened} 次"
    );
    assert_untouched(outside);
}

fn until_ok(stop: &AtomicBool, mut step: impl FnMut() -> std::io::Result<()>) {
    // 工具正开着里面的文件时，改名会失败，再试。
    while step().is_err() && !stop.load(Ordering::Relaxed) {
        std::thread::yield_now();
    }
}

/// #66 的 Windows 版：用改名把真目录和 junction 来回对调。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn survives_directory_swaps() {
    let (dir, tb) = toolbox();
    let outside = outside();
    let ws: PathBuf = dir.path().into();
    std::fs::create_dir(ws.join("sub")).unwrap();
    std::fs::write(ws.join(r"sub\keep"), "").unwrap();
    junction::create(&ws.join("lnk"), outside.path());
    race(&tb, outside.path(), move |stop| {
        for (from, to) in [("sub", "real"), ("lnk", "sub"), ("sub", "lnk"), ("real", "sub")] {
            until_ok(stop, || {
                // `sub` 不在的那一刻，写文件的工具会新建一个同名的真目录，挡住改名。只有本线程会换上 junction，
                // 所以这时的 `sub` 一定是真目录，可以删。
                if to == "sub" {
                    let _ = std::fs::remove_dir_all(ws.join(to));
                }
                std::fs::rename(ws.join(from), ws.join(to))
            });
        }
    })
    .await;
}

/// 同一个目录原地在普通目录和 junction 之间来回变。只有空目录能变，所以每次先清空。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn survives_in_place_junctions() {
    let (dir, tb) = toolbox();
    let outside = outside();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let target = outside.path().to_path_buf();
    race(&tb, outside.path(), move |stop| {
        // 这时 `sub` 一定是普通目录（只有本线程改它），按路径删不会删到外面。
        until_ok(stop, || {
            let _ = std::fs::remove_file(sub.join("w"));
            let _ = std::fs::remove_dir_all(sub.join("d"));
            junction::try_set(&sub, &target)
        });
        // 停下时上一步可能没变成 junction，这一步就会失败。
        until_ok(stop, || junction::try_clear(&sub));
    })
    .await;
}
