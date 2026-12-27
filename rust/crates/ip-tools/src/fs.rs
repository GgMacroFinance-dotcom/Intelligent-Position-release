//! 文件工具。打开和读写都是同步系统调用（见 `safe_fs`），放在 `spawn_blocking` 里执行，不阻塞运行时。

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::paths::PathError;
use crate::safe_fs::{self, Access, OpenError, Root};
use crate::{ToolOutput, Toolbox, paths, truncate_output};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadArgs {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteArgs {
    path: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListArgs {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditArgs {
    path: String,
    old_string: String,
    new_string: String,
    #[serde(default)]
    replace_all: bool,
}

/// 最多列出的目录项数。
const MAX_ENTRIES: usize = 1000;

/// 在阻塞线程里打开工作目录，再执行 `f`。`f` 出错时返回给模型的说明。
async fn with_root(tb: &Toolbox, f: impl FnOnce(&Root) -> Result<ToolOutput, String> + Send + 'static) -> ToolOutput {
    let (workspace, openat2) = (tb.workspace().to_path_buf(), tb.openat2);
    let run = move || {
        let root = safe_fs::open_root(&workspace, openat2).map_err(|e| open_failed("打开", "工作目录", e))?;
        f(&root)
    };
    match tokio::task::spawn_blocking(run).await {
        Ok(Ok(out)) => out,
        Ok(Err(message)) => ToolOutput::err(message),
        Err(e) => ToolOutput::err(format!("文件工具内部错误：{e}")),
    }
}

/// 打开失败时给模型的说明。
fn open_failed(action: &str, raw: &str, e: OpenError) -> String {
    match e {
        OpenError::Escapes => PathError::Escapes(raw.into()).to_string(),
        OpenError::Link => PathError::Symlink(raw.into()).to_string(),
        #[cfg(windows)]
        OpenError::Name(why) => PathError::Name(raw.into(), why).to_string(),
        OpenError::Io(e) => format!("{action} {raw} 失败：{e}"),
    }
}

fn open(root: &Root, rel: &Path, raw: &str, action: &str, access: Access) -> Result<File, String> {
    safe_fs::open_file(root, rel, access).map_err(|e| open_failed(action, raw, e))
}

#[cfg(windows)]
pub(crate) fn open_for_read(workspace: &Path, rel: &Path) -> Result<File, String> {
    let root = safe_fs::open_root(workspace, true).map_err(|e| open_failed("打开", "工作目录", e))?;
    open(&root, rel, &rel.to_string_lossy(), "读取", Access::Read)
}

fn read_text(file: &mut File, raw: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|e| format!("读取 {raw} 失败：{e}"))?;
    String::from_utf8(bytes).map_err(|_| format!("{raw} 不是 UTF-8 文本文件"))
}

fn relative(raw: &str) -> Result<PathBuf, ToolOutput> {
    paths::relative(raw).map_err(|e| ToolOutput::err(e.to_string()))
}

pub async fn read_file(tb: &Toolbox, a: ReadArgs) -> ToolOutput {
    let rel = match relative(&a.path) {
        Ok(p) => p,
        Err(out) => return out,
    };
    let max_output = tb.limits.max_output;
    with_root(tb, move |root| {
        let mut file = open(root, &rel, &a.path, "读取", Access::Read)?;
        let text = read_text(&mut file, &a.path)?;
        Ok(ToolOutput::ok(truncate_output(text, max_output, 0)))
    })
    .await
}

pub async fn write_file(tb: &Toolbox, a: WriteArgs) -> ToolOutput {
    let rel = match relative(&a.path) {
        Ok(p) => p,
        Err(out) => return out,
    };
    if rel.as_os_str().is_empty() {
        return ToolOutput::err("不能写入工作目录本身");
    }
    with_root(tb, move |root| {
        if let Some(parent) = rel.parent() {
            safe_fs::create_dirs(root, parent).map_err(|e| match e {
                OpenError::Io(e) => format!("创建目录失败：{e}"),
                e => open_failed("创建目录", &a.path, e),
            })?;
        }
        let mut file = open(root, &rel, &a.path, "写入", Access::Replace)?;
        file.write_all(a.content.as_bytes())
            .map_err(|e| format!("写入 {} 失败：{e}", a.path))?;
        Ok(ToolOutput::ok(format!("已写入 {}（{} 字节）", a.path, a.content.len())))
    })
    .await
}

pub async fn list_dir(tb: &Toolbox, a: ListArgs) -> ToolOutput {
    let raw = a.path.unwrap_or_else(|| ".".into());
    let rel = match relative(&raw) {
        Ok(p) => p,
        Err(out) => return out,
    };
    with_root(tb, move |root| {
        let listing = safe_fs::list(root, &rel, MAX_ENTRIES).map_err(|e| open_failed("读取目录", &raw, e))?;
        let mut names: Vec<String> = listing
            .entries
            .into_iter()
            .map(|(mut name, is_dir)| {
                if is_dir {
                    name.push('/');
                }
                name
            })
            .collect();
        names.sort();
        let mut out = names.join("\n");
        if listing.more > 0 {
            out.push_str(&format!("\n[还有 {} 项未列出]", listing.more));
        }
        Ok(ToolOutput::ok(out))
    })
    .await
}

pub async fn edit_file(tb: &Toolbox, a: EditArgs) -> ToolOutput {
    if a.old_string.is_empty() {
        return ToolOutput::err("old_string 不能为空；新建文件请用 write_file");
    }
    if a.old_string == a.new_string {
        return ToolOutput::err("old_string 和 new_string 相同，没有要改的");
    }
    let rel = match relative(&a.path) {
        Ok(p) => p,
        Err(out) => return out,
    };
    with_root(tb, move |root| {
        // 读和写回用同一个打开的文件，中间路径被换掉也写不到别处。
        let mut file = open(root, &rel, &a.path, "读取", Access::Edit)?;
        let text = read_text(&mut file, &a.path)?;
        let count = text.matches(a.old_string.as_str()).count();
        if count == 0 {
            return Err(format!(
                "在 {} 里没找到 old_string；先用 read_file 看一下当前内容",
                a.path
            ));
        }
        if count > 1 && !a.replace_all {
            return Err(format!(
                "old_string 在 {} 里出现了 {count} 次；加上前后文让它唯一，或设 replace_all",
                a.path
            ));
        }
        let updated = if a.replace_all {
            text.replace(a.old_string.as_str(), &a.new_string)
        } else {
            text.replacen(a.old_string.as_str(), &a.new_string, 1)
        };
        let write_back = |file: &mut File| -> std::io::Result<()> {
            file.rewind()?;
            file.set_len(0)?;
            file.write_all(updated.as_bytes())
        };
        write_back(&mut file).map_err(|e| format!("写入 {} 失败：{e}", a.path))?;
        Ok(ToolOutput::ok(format!("已修改 {}（替换 {count} 处）", a.path)))
    })
    .await
}
