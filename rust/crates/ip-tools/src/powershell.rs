//! Windows 上的 `shell`：系统自带的 Windows PowerShell 5.1（docs/ip/desktop.md 6.1）。没有隔离。

use std::path::{Path, PathBuf};

use tokio::process::Command;

/// `shell` 工具在 Windows 上的说明。模型习惯写 bash，把 5.1 最常踩的几处不同写明。
pub(crate) const DESCRIPTION: &str = "在工作目录里用 Windows PowerShell 5.1 执行一条命令，返回合并后的 stdout/stderr 和退出码。\
    这是 PowerShell，不是 bash：没有 `&&`、`||`，用 `;` 或 `if ($?) { }`；没有 grep、head、sed，\
    用 Select-String、Select-Object -First、-replace；不一定装了 python。写文本文件优先用 write_file。";

/// 从 harness 带给命令的环境变量，都不是密钥：找系统目录、可执行文件、临时目录和用户目录要用。
/// 其余一律不带，模型和渠道的密钥不会进到命令里。
const ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "TEMP",
    "TMP",
    "USERNAME",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROCESSOR_ARCHITECTURE",
];

/// 放在命令前面。5.1 默认用系统代码页（中文 Windows 是 GBK）收发文字，`>` 写出 UTF-16，都改成 UTF-8，
/// 否则输出是乱码、`read_file` 读不了它写的文件。进度条会混进输出，关掉。
///
/// 两个基本模块先按名字载入：不写的话，第一次用到 `Test-Path` 这类命令时，PowerShell 可能把机器上装的所有模块
/// 都分析一遍来找它在哪。装了很多模块的 GitHub Windows 机器上，一条 `Test-Path` 要 12 到 20 秒，先载入后是 0.4 秒。
const PRELUDE: &str = "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); \
    $OutputEncoding = [Text.UTF8Encoding]::new($false); \
    $PSDefaultParameterValues['*:Encoding'] = 'utf8'; \
    $ProgressPreference = 'SilentlyContinue'; \
    Import-Module Microsoft.PowerShell.Management, Microsoft.PowerShell.Utility\n";

/// 放在命令后面，和 `sh -c` 一样以最后一条命令的结果作退出码。外部程序的退出码原样传出来，
/// 不加的话 PowerShell 一律变成 1。
const POSTLUDE: &str = "\nif (-not $?) { if ($LASTEXITCODE) { exit $LASTEXITCODE }; exit 1 }; exit 0";

pub(crate) fn command(workspace: &Path, script: &str) -> Command {
    // 写全路径：只写名字的话 Windows 会先在程序所在目录和当前目录里找。
    let system = std::env::var_os("SYSTEMROOT").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut cmd = Command::new(system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    cmd.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-OutputFormat",
        "Text",
        "-Command",
    ])
    .arg(format!("{PRELUDE}{script}{POSTLUDE}"))
    .current_dir(plain(workspace))
    .env_clear()
    // Python 往管道里写默认也用系统代码页。
    .env("PYTHONUTF8", "1");
    for var in ENV {
        if let Some(value) = std::env::var_os(var) {
            cmd.env(var, value);
        }
    }
    cmd
}

/// `canonicalize` 给的是 `\\?\C:\…`，很多程序不认这种当前目录，换回 `C:\…`。网络路径（`\\?\UNC\…`）不动。
fn plain(path: &Path) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}
