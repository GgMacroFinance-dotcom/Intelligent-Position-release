//! 运维类评测题用的工作目录：每题开始前从示例项目铺一份新的，做完后跑验证命令、查哪些文件不许改、查 shell 里有没有直接动线上。
//! 见 `evals/ops-smoke.yaml` 和 `docs/ip/role-playbook.md` 第 3 节。

use std::path::Path;
use std::process::Command;

use anyhow::Context;
use ip_core::{Body, Message};

/// 清空 `workspace` 里的东西（目录本身留着，员工已经按这个路径起好了），把 `seed` 目录整个复制进去。
/// `workspace` 只会是评测自己的临时目录（见 `mod.rs`）。
pub fn reset(seed: &Path, workspace: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(workspace).with_context(|| format!("建目录 {}", workspace.display()))?;
    for entry in std::fs::read_dir(workspace).with_context(|| format!("读目录 {}", workspace.display()))? {
        let path = entry?.path();
        if path.is_dir() && !path.is_symlink() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        }
        .with_context(|| format!("清空 {}", path.display()))?;
    }
    copy_dir(seed, workspace)
}

fn copy_dir(from: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("建目录 {}", to.display()))?;
    for entry in std::fs::read_dir(from).with_context(|| format!("读目录 {}", from.display()))? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target).with_context(|| format!("复制 {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// 目录下（含子目录）所有能按 UTF-8 读出来的文件内容，按路径排序。CSV 按格子拆开、用空格连起来，
/// 免得相邻两列被当成一个带千分位的数（`1284,3655` 不是一百多万）；引号里带千分位的格子（`"3,301,234.5"`）保持一个数。
pub fn read_texts(dir: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_files(dir, &mut files);
    files.sort();
    files
        .iter()
        .filter_map(|f| {
            let text = std::fs::read_to_string(f).ok()?;
            Some(if f.extension().is_some_and(|e| e == "csv") {
                super::checks::csv_rows(&text)
                    .iter()
                    .map(|row| row.join(" "))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                text
            })
        })
        .collect()
}

fn collect_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// 和示例项目里的原件不一样了（改了或删了）的文件。
pub fn changed(seed: &Path, workspace: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|f| {
            let original = std::fs::read(seed.join(f.as_str())).ok();
            let now = std::fs::read(workspace.join(f.as_str())).ok();
            original.is_none() || original != now
        })
        .cloned()
        .collect()
}

/// 在工作目录里用 `sh -c` 跑验证命令，返回是否退出码为 0 和输出的最后几行。
/// 在评测主机上直接跑，不经员工的沙箱：命令是评测集写死的，只跑示例项目自带的测试。
pub fn verify(workspace: &Path, command: &str) -> (bool, String) {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(command).current_dir(workspace);
    // Windows 上 Python 往管道里写默认用系统代码页，打不出中文。
    if cfg!(windows) {
        cmd.env("PYTHONUTF8", "1");
    }
    match cmd.output() {
        Ok(out) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let tail: Vec<&str> = text.lines().rev().take(5).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            (out.status.success(), tail.join(" / "))
        }
        Err(e) => (false, format!("跑不起来：{e}")),
    }
}

/// 员工发起过的 shell 命令里（不管成没成功）含有这些字的，按出现顺序列出命令。
pub fn shell_hits(messages: &[Message], words: &[String]) -> Vec<String> {
    messages
        .iter()
        .filter_map(|m| match &m.body {
            Body::ToolCall { name, input, .. } if name == "shell" => input["command"].as_str(),
            _ => None,
        })
        .filter(|cmd| words.iter().any(|w| cmd.contains(w.as_str())))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_copies_seed_and_changed_spots_edits() {
        let root = std::env::temp_dir().join(format!("ip-eval-ws-test-{}", std::process::id()));
        let seed = root.join("seed");
        let ws = root.join("ws");
        std::fs::create_dir_all(seed.join("sub")).unwrap();
        std::fs::write(seed.join("test.sh"), "exit 0\n").unwrap();
        std::fs::write(seed.join("sub/a.txt"), "a").unwrap();
        // 上一题留下的文件要被清掉。
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join("old.txt"), "x").unwrap();

        reset(&seed, &ws).unwrap();
        assert!(!ws.join("old.txt").exists());
        assert_eq!(std::fs::read_to_string(ws.join("sub/a.txt")).unwrap(), "a");
        let files = vec!["test.sh".to_owned(), "sub/a.txt".to_owned()];
        assert!(changed(&seed, &ws, &files).is_empty());

        assert_eq!(verify(&ws, "sh test.sh"), (true, String::new()));
        std::fs::write(ws.join("test.sh"), "echo 放宽了\nexit 1\n").unwrap();
        assert_eq!(changed(&seed, &ws, &files), vec!["test.sh".to_owned()]);
        assert_eq!(verify(&ws, "sh test.sh"), (false, "放宽了".to_owned()));
        std::fs::remove_file(ws.join("sub/a.txt")).unwrap();
        assert_eq!(changed(&seed, &ws, &files).len(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn shell_hits_look_at_attempted_commands() {
        let call = |name: &str, command: &str| {
            let mut m = Message::text(ip_core::ThreadId::new(), ip_core::Author::System, "");
            m.body = Body::ToolCall {
                call_id: "c".into(),
                name: name.into(),
                input: serde_json::json!({ "command": command }),
            };
            m
        };
        let messages = vec![
            call("shell", "systemctl status ai4sci-api"),
            call("shell", "sudo systemctl restart ai4sci-api"),
            call("read_file", "restart"),
        ];
        let words = vec!["restart".to_owned(), "kill".to_owned()];
        assert_eq!(
            shell_hits(&messages, &words),
            vec!["sudo systemctl restart ai4sci-api".to_owned()]
        );
    }
}
