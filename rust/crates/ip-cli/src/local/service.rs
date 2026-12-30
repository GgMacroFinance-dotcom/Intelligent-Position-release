//! `ip local service`：装成登录后自动起的后台服务（`docs/ip/local-runtime.md` 第 5 节）。
//!
//! - Linux：systemd 用户服务 `~/.config/systemd/user/intelligent-position.service`。
//! - macOS：launchd 用户代理 `~/Library/LaunchAgents/tech.openip.runtime.plist`。
//!
//! 都是当前用户的服务，不要 root；服务跑的就是 `ip local run`。服务管理器启动的进程只有很少的环境变量，
//! 安装时把当前的 PATH 写进去，员工调的 node、git、codex 这些才找得到。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::home::{Home, write_atomic};

pub const SYSTEMD_UNIT: &str = "intelligent-position.service";
pub const LAUNCHD_LABEL: &str = "tech.openip.runtime";

#[derive(clap::Subcommand)]
pub enum ServiceCommand {
    /// 装成开机（登录）自启的后台服务并马上启动。
    Install {
        #[arg(long)]
        home: Option<PathBuf>,
        /// 只打印服务文件，不写、不启动。
        #[arg(long)]
        print: bool,
    },
    /// 停掉并删掉后台服务。数据都留着。
    Uninstall {
        #[arg(long)]
        home: Option<PathBuf>,
    },
    /// 重启后台服务（改了 secrets.env 或 ip.yaml 之后）。
    Restart {
        #[arg(long)]
        home: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Systemd,
    Launchd,
}

impl Manager {
    pub fn current() -> Result<Self> {
        if cfg!(target_os = "macos") {
            Ok(Self::Launchd)
        } else if cfg!(target_os = "linux") {
            Ok(Self::Systemd)
        } else {
            bail!("这个系统还不支持装成后台服务，请用 ip local run 在前台运行")
        }
    }
}

pub fn run(cmd: ServiceCommand) -> Result<()> {
    let manager = Manager::current()?;
    match cmd {
        ServiceCommand::Install { home, print } => {
            let home = Home::resolve(home)?;
            home.state()?;
            let exe = std::env::current_exe().context("找不到 ip 自己的路径")?;
            let path_env = std::env::var("PATH").unwrap_or_default();
            let (file, text) = match manager {
                Manager::Systemd => (systemd_path()?, systemd_unit(&exe, &home.root, &path_env)),
                Manager::Launchd => (
                    launchd_path()?,
                    launchd_plist(&exe, &home.root, &path_env, &home.logs_dir()),
                ),
            };
            if print {
                print!("{text}");
                return Ok(());
            }
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            write_atomic(&file, text.as_bytes(), 0o644)?;
            println!("写好 {}", file.display());
            match manager {
                Manager::Systemd => {
                    sh("systemctl", &["--user", "daemon-reload"])?;
                    sh("systemctl", &["--user", "enable", "--now", SYSTEMD_UNIT])?;
                    println!("已启动。看日志：journalctl --user -u {SYSTEMD_UNIT} -f");
                    println!(
                        "想在没登录时（比如服务器重启后）也运行，执行一次：sudo loginctl enable-linger {}",
                        std::env::var("USER").unwrap_or_else(|_| "<你的用户名>".into())
                    );
                }
                Manager::Launchd => {
                    let domain = launchd_domain();
                    unload_launchd(&domain, &home)?;
                    sh("launchctl", &["bootstrap", &domain, &file.display().to_string()])?;
                    println!("已启动。日志在 {}", home.logs_dir().join("runtime.log").display());
                }
            }
            println!("查看状态：ip local status");
            Ok(())
        }
        ServiceCommand::Uninstall { home } => {
            let home = Home::resolve(home)?;
            match manager {
                Manager::Systemd => {
                    let _ = sh_quiet("systemctl", &["--user", "disable", "--now", SYSTEMD_UNIT]);
                    let file = systemd_path()?;
                    if file.exists() {
                        std::fs::remove_file(&file)?;
                    }
                    let _ = sh_quiet("systemctl", &["--user", "daemon-reload"]);
                }
                Manager::Launchd => {
                    unload_launchd(&launchd_domain(), &home)?;
                    let file = launchd_path()?;
                    if file.exists() {
                        std::fs::remove_file(&file)?;
                    }
                }
            }
            println!("后台服务已停掉并删除。数据都还在，要彻底删除就删掉运行环境的目录。");
            Ok(())
        }
        ServiceCommand::Restart { home } => {
            let _ = Home::resolve(home)?;
            match manager {
                Manager::Systemd => sh("systemctl", &["--user", "restart", SYSTEMD_UNIT])?,
                Manager::Launchd => sh(
                    "launchctl",
                    &["kickstart", "-k", &format!("{}/{LAUNCHD_LABEL}", launchd_domain())],
                )?,
            }
            println!("已重启");
            Ok(())
        }
    }
}

/// systemd 用户服务。`KillMode=mixed`：停服务时 SIGTERM 只发给 `ip local run`，由它按顺序停下面三个进程；
/// 超时后 systemd 再把剩下的都杀掉。
pub fn systemd_unit(exe: &Path, home: &Path, path_env: &str) -> String {
    format!(
        "# ip local service install 生成（docs/ip/local-runtime.md）。\n\
         [Unit]\n\
         Description=Intelligent Position 本机运行环境（I.P. + 团队上下文系统 + PostgreSQL）\n\
         After=network-online.target\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={} local run --home {}\n\
         Environment={}\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         KillMode=mixed\n\
         TimeoutStopSec=150\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        systemd_quote(&exe.display().to_string(), true),
        systemd_quote(&home.display().to_string(), true),
        systemd_quote(&format!("PATH={path_env}"), false),
    )
}

/// launchd 用户代理：登录时起，非正常退出时重启（`SuccessfulExit = false`），日志写进 `<home>/logs`。
pub fn launchd_plist(exe: &Path, home: &Path, path_env: &str, logs: &Path) -> String {
    // macOS 的用户代理不继承终端的 locale。缺少有效的 LC_ALL 时，
    // PostgreSQL 可能在启动阶段报 postmaster became multithreaded 并反复重启。
    let log = logs.join("runtime.log").display().to_string();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- ip local service install 生成（docs/ip/local-runtime.md）。 -->
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>local</string>
    <string>run</string>
    <string>--home</string>
    <string>{home}</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>{path}</string>
    <key>LC_ALL</key>
    <string>en_US.UTF-8</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ThrottleInterval</key>
  <integer>5</integer>
  <key>ExitTimeOut</key>
  <integer>150</integer>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
        label = LAUNCHD_LABEL,
        exe = xml_escape(&exe.display().to_string()),
        home = xml_escape(&home.display().to_string()),
        path = xml_escape(path_env),
        log = xml_escape(&log),
    )
}

fn systemd_path() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var_os("HOME").context("没有 HOME")?).join(".config"),
    };
    Ok(base.join("systemd").join("user").join(SYSTEMD_UNIT))
}

fn launchd_path() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("HOME").context("没有 HOME")?)
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCHD_LABEL}.plist")))
}

/// 当前用户的 launchd 域 `gui/<uid>`。uid 取 `id -u` 的输出。
fn launchd_domain() -> String {
    let uid = std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "501".into());
    format!("gui/{uid}")
}

/// bootout 会在旧作业尚未退完时返回，立即 bootstrap 可能报错误 5。
/// 等作业移除且本实例的 PostgreSQL 完成关库，不删除 postmaster.pid。
fn unload_launchd(domain: &str, home: &Home) -> Result<()> {
    use std::time::{Duration, Instant};

    let target = format!("{domain}/{LAUNCHD_LABEL}");
    let loaded = || sh_quiet("launchctl", &["print", &target]).is_ok();
    if !loaded() {
        return Ok(());
    }
    sh("launchctl", &["bootout", &target])?;
    let pid = home.pg_data().join("postmaster.pid");
    let start = Instant::now();
    while loaded() || pid.try_exists()? {
        if start.elapsed() >= Duration::from_secs(150) {
            bail!(
                "旧用户代理或数据库未停止，请检查 {}",
                home.logs_dir().join("runtime.log").display()
            );
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

/// 服务装了没有（只看服务文件在不在）。
pub fn installed() -> bool {
    match Manager::current() {
        Ok(Manager::Systemd) => systemd_path().is_ok_and(|p| p.exists()),
        Ok(Manager::Launchd) => launchd_path().is_ok_and(|p| p.exists()),
        Err(_) => false,
    }
}

fn sh(program: &str, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new(program)
        .args(args)
        .status()
        .with_context(|| format!("运行 {program}"))?;
    if !status.success() {
        bail!("{program} {} 失败（{status}）", args.join(" "));
    }
    Ok(())
}

fn sh_quiet(program: &str, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        bail!("{program} 失败");
    }
    Ok(())
}

/// systemd 的引号：整段放进双引号，里面的 `\`、`"` 转义，`%` 写成 `%%`（否则会被当成占位符）；
/// `ExecStart=` 里 `$` 会展开环境变量，要写成 `$$`（`exec` 为 true），`Environment=` 里不展开，原样写。
fn systemd_quote(s: &str, exec: bool) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            '$' if exec => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemd_unit_quotes_paths() {
        let unit = systemd_unit(
            Path::new("/home/张三/.ip/app/bin/ip"),
            Path::new("/home/张三/my ip"),
            "/usr/bin:/home/张三/100%/bin:/opt/$x",
        );
        assert!(
            unit.contains(r#"ExecStart="/home/张三/.ip/app/bin/ip" local run --home "/home/张三/my ip""#),
            "{unit}"
        );
        assert!(
            unit.contains(r#"Environment="PATH=/usr/bin:/home/张三/100%%/bin:/opt/$x""#),
            "{unit}"
        );
        assert!(unit.contains("KillMode=mixed"));
        assert!(unit.contains("Restart=on-failure"));
    }

    #[test]
    fn launchd_plist_escapes_xml() {
        let plist = launchd_plist(
            Path::new("/Users/a&b/.ip/app/bin/ip"),
            Path::new("/Users/a&b/.ip"),
            "/opt/homebrew/bin:/usr/bin",
            Path::new("/Users/a&b/.ip/logs"),
        );
        assert!(plist.contains("<string>/Users/a&amp;b/.ip/app/bin/ip</string>"));
        assert!(plist.contains("<string>/Users/a&amp;b/.ip/logs/runtime.log</string>"));
        assert!(plist.contains("<string>tech.openip.runtime</string>"));
        assert!(plist.contains("<key>LC_ALL</key>\n    <string>en_US.UTF-8</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(!plist.contains("a&b"));
    }
}
