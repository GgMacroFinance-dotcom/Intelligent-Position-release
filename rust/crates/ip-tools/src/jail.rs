//! 外部引擎进程的外层沙箱（`docs/ip/m2-spec.md` D-73）。
//!
//! Codex、Claude Code、Antigravity 各有自己的沙箱，但只管它们执行的命令，引擎进程本身（读文件、改文件的工具）
//! 跑在服务的权限下：能读别的员工的工作目录、服务的数据目录、本机 PostgreSQL 的套接字和用户目录里的凭据。
//! Linux 上用 bubblewrap 把整个引擎进程包起来：
//!
//! - 根目录只读挂进去（引擎要用系统里的 node、git 等），新的 `/proc`、`/dev`、`/tmp`；
//! - 藏起来的目录（服务的数据目录、`/home`、`/root`、服务的工作目录等）换成空的 tmpfs，藏起来的文件换成 `/dev/null`；
//! - 引擎的安装目录（在 PATH 里找到的可执行文件，和它 `#!` 行指定的解释器）只读挂回来；
//! - 这一轮要写的目录（工作目录、这个员工的引擎目录、订阅目录）可写挂回来，路径和宿主机上一样，命令行参数不用改；
//! - 新的 pid/ipc/uts 命名空间，保留网络（引擎要连模型接口和本服务的 `/mcp`），父进程退出时一起退出。
//!
//! 引擎自己的沙箱（Codex 的 `--sandbox`、Claude Code 的 `sandbox.enabled`）在里面照常起，是第二层。
//! 构造时试一次在外层里再起 bwrap，起不来时记下原因，由 `ip check` 告警。
//!
//! macOS 上不包外层：Seatbelt 不能嵌套，包了以后 Codex、Claude Code 自己的沙箱就起不来，
//! 在 macOS 上靠它们自己的 Seatbelt 沙箱。

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

use crate::sandbox::{SandboxError, find_in_path, own_process_group};

/// 外部引擎进程的外层沙箱。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineJail {
    Bubblewrap {
        bwrap: PathBuf,
        /// 藏起来的路径（已解析成真实路径、去重）。
        hidden: Vec<PathBuf>,
        /// 额外只读挂回来的路径（配置里的 `sandbox.engine_read_paths`）。
        readable: Vec<PathBuf>,
        /// 在外层里再起 bwrap 失败的原因；成功时为 `None`。
        nested: Option<String>,
    },
    /// 不包外层，引擎进程跑在服务的权限下。
    None,
}

impl EngineJail {
    /// 找到 bwrap，用 `hidden`、`readable` 实际起一次空的外层确认可用，再试一次在里面起 bwrap。
    /// 外层起不来时报错；里面起不来只记下原因。不存在的路径直接跳过。
    pub async fn bubblewrap(hidden: Vec<PathBuf>, readable: Vec<PathBuf>) -> Result<Self, SandboxError> {
        let bwrap = find_in_path("bwrap").ok_or(SandboxError::NotFound)?;
        let mut jail = Self::Bubblewrap {
            hidden: existing(hidden),
            readable: existing(readable),
            bwrap: bwrap.clone(),
            nested: None,
        };
        // 同一进程里可能几次并发检查（并行跑的测试、几个岗位同时起引擎）：目录名带上进程内的序号，免得一次删了另一次还在用的目录。
        static CHECKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = CHECKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ip-engine-jail-check-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir)
            .map_err(|e| SandboxError::Unusable(format!("创建 {} 失败：{e}", dir.display())))?;
        let outer = run(jail.command("true", &dir, &[])).await;
        let nested = if outer.is_ok() {
            let mut cmd = jail.command(&bwrap.display().to_string(), &dir, &[]);
            cmd.args([
                "--ro-bind",
                "/",
                "/",
                "--proc",
                "/proc",
                "--dev",
                "/dev",
                "--unshare-all",
            ]);
            cmd.args(["--die-with-parent", "--", "true"]);
            run(cmd).await.err()
        } else {
            None
        };
        let _ = std::fs::remove_dir_all(&dir);
        outer.map_err(SandboxError::Unusable)?;
        if let Self::Bubblewrap { nested: n, .. } = &mut jail {
            *n = nested;
        }
        Ok(jail)
    }

    /// 默认藏起来的路径：服务的数据目录和工作目录、用户目录、可移动介质、数据库和 Docker 的套接字。
    /// `home` 是服务自己的 `HOME`。
    pub fn default_hidden(data_dir: &Path, cwd: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = [
            "/home",
            "/root",
            "/mnt",
            "/media",
            "/srv",
            "/run/postgresql",
            "/run/docker.sock",
            "/var/run/docker.sock",
            "/run/containerd",
        ]
        .map(PathBuf::from)
        .into();
        v.push(data_dir.to_path_buf());
        // 服务的工作目录里常放着 ip.yaml 和 .env。是 `/` 或系统目录时不藏，否则引擎连 node 都找不到。
        if let Some(cwd) = cwd.filter(|c| !is_system_dir(c)) {
            v.push(cwd.to_path_buf());
        }
        if let Some(home) = home.filter(|h| !is_system_dir(h)) {
            v.push(home.to_path_buf());
        }
        v
    }

    pub fn is_isolated(&self) -> bool {
        matches!(self, Self::Bubblewrap { .. })
    }

    /// 在外层里起不来引擎自己的沙箱时的原因。
    pub fn nested_problem(&self) -> Option<&str> {
        match self {
            Self::Bubblewrap { nested, .. } => nested.as_deref(),
            Self::None => None,
        }
    }

    /// 构造在工作目录 `workspace` 里执行 `program` 的命令，`writable` 是这一轮要写的目录（`workspace` 本身总是可写）。
    /// 调用方再加参数和环境变量：参数接在 `program` 后面，环境变量由 bwrap 原样传进去。
    ///
    /// 环境变量清空（只留 `PATH`）、单独成一个进程组、丢掉时杀掉，和不包外层时一样。
    pub fn command(&self, program: &str, workspace: &Path, writable: &[&Path]) -> Command {
        let mut cmd = match self {
            Self::None => {
                let mut cmd = Command::new(program);
                cmd.current_dir(workspace);
                cmd
            }
            Self::Bubblewrap {
                bwrap,
                hidden,
                readable,
                ..
            } => {
                let mut cmd = Command::new(bwrap);
                cmd.args(bwrap_args(hidden, readable, program, workspace, writable));
                cmd.arg(program).current_dir(workspace);
                cmd
            }
        };
        cmd.env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        own_process_group(&mut cmd);
        if let Some(path) = std::env::var_os("PATH") {
            cmd.env("PATH", path);
        }
        cmd
    }
}

/// `program` 之前的 bwrap 参数。挂载按顺序生效：先只读挂根目录，再藏，再只读挂回引擎的安装目录，最后可写挂回要写的目录。
pub(crate) fn bwrap_args(
    hidden: &[PathBuf],
    readable: &[PathBuf],
    program: &str,
    workspace: &Path,
    writable: &[&Path],
) -> Vec<String> {
    let mut a: Vec<String> = [
        "--ro-bind",
        "/",
        "/",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
    ]
    .map(String::from)
    .into();
    let s = |p: &Path| p.display().to_string();
    for h in hidden {
        if h.is_dir() {
            a.extend(["--tmpfs".into(), s(h)]);
        } else {
            a.extend(["--ro-bind".into(), "/dev/null".into(), s(h)]);
        }
    }
    let mut ro: Vec<PathBuf> = install_dirs(program);
    ro.extend(readable.iter().cloned());
    for r in dedup(ro) {
        if r.exists() {
            a.extend(["--ro-bind".into(), s(&r), s(&r)]);
        }
    }
    let workspace = real(workspace);
    let mut rw = vec![workspace.clone()];
    rw.extend(writable.iter().map(|p| real(p)));
    for w in dedup(rw) {
        a.extend(["--bind".into(), s(&w), s(&w)]);
    }
    a.extend(["--chdir".into(), s(&workspace)]);
    a.extend(
        [
            "--unshare-all",
            "--share-net",
            "--die-with-parent",
            "--new-session",
            "--",
        ]
        .map(String::from),
    );
    a
}

/// 引擎的安装目录：在 PATH 里找到的文件和它的真实路径所在的目录（目录叫 `bin` 时取上一级，npm、pip 装的
/// 程序在 `<前缀>/bin` 下，实际代码在 `<前缀>/lib`），再加上 `#!` 行里的解释器的。
pub(crate) fn install_dirs(program: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(path) = locate(program) else {
        return out;
    };
    add_install_dirs(&path, &mut out);
    if let Some(interp) = shebang(&path).and_then(|p| locate(&p)) {
        add_install_dirs(&interp, &mut out);
    }
    out
}

fn add_install_dirs(path: &Path, out: &mut Vec<PathBuf>) {
    for p in [path.to_path_buf(), real(path)] {
        if let Some(dir) = p.parent() {
            let prefix = match (dir.file_name(), dir.parent()) {
                (Some(n), Some(parent)) if n == "bin" => parent,
                _ => dir,
            };
            if !is_system_dir(prefix) {
                out.push(prefix.to_path_buf());
            }
        }
    }
}

/// 带 `/` 的按路径找，否则在 PATH 里找。
fn locate(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let p = PathBuf::from(program);
        p.is_file().then(|| real(&p))
    } else {
        find_in_path(program)
    }
}

/// `#!/usr/bin/env node` 取 `node`，`#!/opt/x/bin/python3 -u` 取 `/opt/x/bin/python3`。
pub(crate) fn shebang(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut buf = [0u8; 256];
    let n = std::fs::File::open(path).ok()?.read(&mut buf).ok()?;
    let line = std::str::from_utf8(&buf[..n])
        .ok()?
        .strip_prefix("#!")?
        .lines()
        .next()?;
    let mut words = line.split_whitespace();
    let first = words.next()?;
    if first.ends_with("/env") {
        words.find(|w| !w.starts_with('-')).map(String::from)
    } else {
        Some(first.to_string())
    }
}

/// 根目录和系统目录本来就只读可见，不用单独挂，也不能藏。
fn is_system_dir(p: &Path) -> bool {
    const SYSTEM: [&str; 10] = [
        "/",
        "/usr",
        "/usr/bin",
        "/usr/local",
        "/usr/local/bin",
        "/bin",
        "/opt",
        "/etc",
        "/sbin",
        "/lib",
    ];
    SYSTEM.iter().any(|s| p == Path::new(s))
}

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn existing(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    dedup(paths.into_iter().filter(|p| p.exists()).map(|p| real(&p)).collect())
}

fn dedup(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for p in paths {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

async fn run(mut cmd: Command) -> Result<(), String> {
    cmd.stdin(Stdio::null());
    let out = cmd.output().await.map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}
