//! 不依赖平台的工具测试，Unix 和 Windows 上都跑。

use crate::paths::windows_name_problem;
use crate::{Limits, Sandbox, Toolbox};

fn toolbox(sb: Sandbox, limits: Limits) -> (tempfile::TempDir, Toolbox) {
    let dir = tempfile::tempdir().unwrap();
    let tb = Toolbox::new(dir.path(), sb, limits).unwrap();
    (dir, tb)
}

fn args(v: serde_json::Value) -> String {
    v.to_string()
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

#[tokio::test]
async fn write_replaces_longer_content_and_reports_wrong_kinds() {
    let (dir, tb) = toolbox(Sandbox::None, Limits::default());
    let write = |path: &str, content: &str| args(serde_json::json!({"path": path, "content": content}));
    let path = |p: &str| args(serde_json::json!({"path": p}));
    assert!(tb.call("write_file", &write("d/r.md", "很长的旧内容")).await.ok);
    assert!(tb.call("write_file", &write("d/r.md", "短")).await.ok);
    assert_eq!(std::fs::read_to_string(dir.path().join("d/r.md")).unwrap(), "短");

    // 文件当目录用、目录当文件用、不存在的，都只报错，不新建东西。
    for (tool, a) in [
        ("write_file", write("d", "x")),
        ("write_file", write("d/r.md/x", "x")),
        ("write_file", write(".", "x")),
        ("read_file", path("d")),
        ("read_file", path(".")),
        ("read_file", path("d/none")),
        ("read_file", path("none/r.md")),
        ("list_dir", path("d/r.md")),
        ("list_dir", path("none")),
    ] {
        let out = tb.call(tool, &a).await;
        assert!(!out.ok, "{tool} {a}：{}", out.output);
    }
    assert_eq!(tb.call("list_dir", &path(".")).await.output, "d/");
    assert_eq!(tb.call("list_dir", &path("d")).await.output, "r.md");
}

#[tokio::test]
async fn list_dir_reads_every_entry() {
    let (dir, tb) = toolbox(Sandbox::None, Limits::default());
    // 名字够长、够多，Windows 上一个 64 KB 的缓冲区装不下，要分几批读。
    for i in 0..1005 {
        std::fs::write(dir.path().join(format!("{i:04}-{}", "x".repeat(60))), "").unwrap();
    }
    let out = tb.call("list_dir", "{}").await;
    assert!(out.ok, "{}", out.output);
    let lines: Vec<&str> = out.output.lines().collect();
    assert_eq!(lines.len(), 1001);
    assert_eq!(lines[1000], "[还有 5 项未列出]");
    let distinct: std::collections::HashSet<_> = lines.iter().collect();
    assert_eq!(distinct.len(), 1001);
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

#[tokio::test]
async fn bad_calls_are_reported_to_model() {
    let (_d, tb) = toolbox(Sandbox::None, Limits::default());
    assert!(!tb.call("rm_rf", "{}").await.ok);
    let out = tb.call("shell", "{\"cmd\": \"ls\"}").await;
    assert!(!out.ok && out.output.contains("参数不合法"), "{}", out.output);
    let out = tb.call("read_file", "not json").await;
    assert!(!out.ok);
    // Windows 上默认不给 shell。
    assert_eq!(tb.specs().len(), if cfg!(windows) { 4 } else { 5 });
}

#[test]
fn truncate_respects_char_boundaries() {
    let s = crate::truncate_output("汉字汉字".into(), 4, 0);
    assert_eq!(s, "汉\n[输出超过上限，省略 9 字节]");
}

#[test]
fn windows_names() {
    for ok in [
        "研报.md",
        "a b.txt",
        ".env",
        "..a",
        "console.txt",
        "COM.txt",
        "COM10",
        "com",
        "LPT",
        "nul-1",
        "a.con",
        "~$x",
    ] {
        assert_eq!(windows_name_problem(ok), None, "{ok}");
    }
    for bad in [
        "",
        ".",
        "..",
        "...",
        "a.",
        "a ",
        " ",
        "C:",
        "C:a",
        "a:b",
        "a::$DATA",
        ":x",
        "a/b",
        "a\\b",
        "a*",
        "a?",
        "a|b",
        "<a",
        "a\"",
        "a\0",
        "a\n",
        "CON",
        "con",
        "Con.txt",
        "nul .txt",
        "NUL.tar.gz",
        "aux",
        "PRN",
        "COM1",
        "com9.log",
        "COM0",
        "LPT1",
        "COM¹",
        "lpt³.x",
        "CONIN$",
        "conout$",
    ] {
        assert!(windows_name_problem(bad).is_some(), "{bad:?}");
    }
}
