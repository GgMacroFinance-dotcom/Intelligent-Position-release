//! 包里的路径能不能用。导入要写进三种系统的文件夹，所以按最严的来：在任何一种系统上会出事的都不接受，
//! 这样同一个包在哪台电脑上都一样。

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

use crate::PackError;

/// 一段路径（一层文件夹或文件名）最多多少字节。Linux 上限是 255，留一点给写文件时的临时后缀。
const MAX_PART: usize = 240;
/// 整条路径最多多少字节。Windows 上还要加上数据目录。
const MAX_PATH: usize = 600;
const MAX_DEPTH: usize = 16;

/// Windows 上不能当文件名的设备名，带不带扩展名都不行。
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

/// 查一条路径，用 `/` 分隔。
pub fn check(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("是空的");
    }
    if path.len() > MAX_PATH {
        return Err("太长了");
    }
    if path.starts_with('/') {
        return Err("是绝对路径");
    }
    if path.chars().any(|c| c.is_control() || invisible(c)) {
        return Err("带看不见的字符");
    }
    if path.contains(['\\', ':', '<', '>', '"', '|', '?', '*']) {
        return Err("带不能用在文件名里的符号");
    }
    if path.split('/').count() > MAX_DEPTH {
        return Err("文件夹层数太多");
    }
    path.split('/').try_for_each(check_part)
}

fn check_part(part: &str) -> Result<(), &'static str> {
    if part.is_empty() {
        return Err("有一段是空的");
    }
    if part == ".." {
        return Err("想跳到外面的文件夹");
    }
    // `.git`、`.env` 这类：仓库的设置能让 git 执行命令。
    if part.starts_with('.') {
        return Err("有一段以点开头");
    }
    if part.len() > MAX_PART {
        return Err("有一段太长了");
    }
    // Windows 会把末尾的点和空格去掉，`x.` 和 `x` 就成了同一个文件。
    if part.ends_with(['.', ' ']) || part.starts_with(' ') {
        return Err("有一段以点或空格结尾，或以空格开头");
    }
    let lower = part.to_lowercase();
    // `git~1` 是 Windows 上 `.git` 的短文件名。
    if lower.starts_with("git~") {
        return Err("是 Windows 上 .git 的别名");
    }
    let stem = lower.split('.').next().unwrap_or("").trim_end();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)))
    };
    if DEVICES.contains(&stem) || numbered("com") || numbered("lpt") {
        return Err("是 Windows 的设备名");
    }
    Ok(())
}

/// 不显示、或会改变文字方向的字符：看上去一样的两个名字其实不同，有的文件系统还会忽略它们。
fn invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// 同名判断用的写法：Windows 和 macOS 默认不分大小写，macOS 还不分带重音字母的两种编码。
fn fold(path: &str) -> String {
    path.nfc().collect::<String>().to_lowercase()
}

/// 查一批文件的路径：每条都能用，没有两条会写到同一个地方，也没有一条把另一条当文件夹。
pub(crate) fn check_all<'a>(paths: impl Iterator<Item = &'a str>) -> Result<(), PackError> {
    let mut seen = HashMap::new();
    for path in paths {
        check(path).map_err(|why| PackError::BadPath(show(path), why))?;
        if seen.insert(fold(path), path).is_some() {
            return Err(PackError::DuplicatePath(show(path)));
        }
    }
    for (folded, path) in &seen {
        let mut parents = folded.match_indices('/').map(|(i, _)| &folded[..i]);
        if parents.any(|dir| seen.contains_key(dir)) {
            return Err(PackError::DuplicatePath(show(path)));
        }
    }
    Ok(())
}

/// 包里来的名字放进提示之前：去掉看不见的字符，太长的截断。
pub(crate) fn show(text: &str) -> String {
    let mut out: String = text
        .chars()
        .map(|c| if c.is_control() || invisible(c) { '�' } else { c })
        .take(120)
        .collect();
    if text.chars().nth(120).is_some() {
        out.push('…');
    }
    out
}
