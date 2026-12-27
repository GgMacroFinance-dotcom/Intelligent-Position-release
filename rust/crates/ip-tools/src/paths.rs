//! 清理模型给的路径：只留相对于工作目录的普通路径段。
//!
//! 真正的边界检查在打开时做（`safe_fs`），和打开是同一步；这里只挡掉一眼就能看出不对的写法。

use std::path::{Component, Path, PathBuf};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PathError {
    #[error("路径必须相对于工作目录：{0}")]
    Absolute(String),
    #[error("路径不能包含 `..`：{0}")]
    ParentDir(String),
    #[error("路径指向工作目录之外：{0}")]
    Escapes(String),
    #[error("路径经过不能安全跟随的符号链接：{0}")]
    Symlink(String),
    #[cfg(windows)]
    #[error("Windows 上不能用这个文件名：{0}（{1}）")]
    Name(String, &'static str),
    #[error("无法解析路径 {0}：{1}")]
    Io(String, String),
}

/// 返回清理后的相对路径（去掉 `.`），空表示工作目录本身。拒绝绝对路径和 `..`，Windows 上还拒绝不能用的文件名：
/// 打开时会再查一遍，这里先查是为了整条路径都没问题才动手，不留下建了一半的目录。
pub fn relative(raw: &str) -> Result<PathBuf, PathError> {
    let mut clean = PathBuf::new();
    for c in Path::new(raw).components() {
        match c {
            Component::Normal(p) => {
                #[cfg(windows)]
                if let Some(why) = p.to_str().and_then(windows_name_problem) {
                    return Err(PathError::Name(raw.into(), why));
                }
                clean.push(p);
            }
            Component::CurDir => {}
            Component::ParentDir => return Err(PathError::ParentDir(raw.into())),
            Component::RootDir | Component::Prefix(_) => return Err(PathError::Absolute(raw.into())),
        }
    }
    Ok(clean)
}

/// 一个路径段能不能在 Windows 上当文件名，不能时返回原因。
///
/// 文件工具在 Windows 上绕过 Win32 的路径解析、直接把名字交给 NT（见 `safe_fs` 的 `windows`），`CON` 不会真的打开
/// 控制台，`x.` 也不会被改成 `x`。照样拒绝它们，因为建出来的文件别的程序打不开、删不掉，或者打开的是另一个东西。
/// `:` 必须挡：`报告.md:x` 写的是藏在文件后面的数据流（NTFS 的 alternate data stream），资源管理器里看不到。
#[cfg(any(windows, test))]
pub(crate) fn windows_name_problem(name: &str) -> Option<&'static str> {
    if name.is_empty() || name == "." || name == ".." {
        return Some("不是文件名");
    }
    if name.contains(':') {
        return Some("不能包含冒号：盘符和“文件:流”的写法都不行");
    }
    if name
        .chars()
        .any(|c| c < ' ' || matches!(c, '<' | '>' | '"' | '/' | '\\' | '|' | '?' | '*'))
    {
        return Some("不能包含控制字符和 < > \" / \\ | ? *");
    }
    if name.ends_with(['.', ' ']) {
        return Some("不能以点或空格结尾");
    }
    // `NUL.txt`、`nul .txt` 和 `NUL` 一样是设备名。
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ');
    let upper = stem.to_uppercase();
    let numbered = |prefix: &str| {
        upper.strip_prefix(prefix).is_some_and(|n| {
            let mut chars = n.chars();
            matches!(chars.next(), Some('0'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
        })
    };
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT")
    {
        return Some("是系统保留的设备名");
    }
    None
}
