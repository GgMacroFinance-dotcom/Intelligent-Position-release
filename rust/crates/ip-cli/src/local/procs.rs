//! 起、等、停本机运行环境的三个进程：PostgreSQL、tcms serve、ip serve。

use std::net::SocketAddr;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use nix::sys::signal::Signal;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, Command};

use super::home::{Home, State};

/// 数据库里给 I.P. 和 TCMS 共用的库名，和 Docker 部署一样（deploy/postgres-init/01-roles.sh）。
pub const DB_NAME: &str = "ip";

/// 起 PostgreSQL：只监听 127.0.0.1，Unix 套接字放在 `<home>/run`，不碰系统默认的 /tmp 或 /var/run。
pub fn spawn_postgres(home: &Home, state: &State) -> Result<Child> {
    std::fs::create_dir_all(home.socket_dir())?;
    let program = state.pg_tool("postgres");
    Command::new(&program)
        .arg("-D")
        .arg(home.pg_data())
        .args(["-p", &state.pg_port.to_string(), "-h", "127.0.0.1", "-k"])
        .arg(home.socket_dir())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("启动 {}", program.display()))
}

/// 等 PostgreSQL 能接受连接。用 `pg_isready`（“正在启动”时它会说不行，单纯 TCP 连得上不算数）。
pub async fn wait_postgres(state: &State, pg: &mut Child, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    let isready = state.pg_tool("pg_isready");
    loop {
        if let Some(status) = pg.try_wait()? {
            bail!("PostgreSQL 启动失败（{status}），看上面它自己打的日志");
        }
        let ok = Command::new(&isready)
            .args(["-q", "-h", "127.0.0.1", "-p", &state.pg_port.to_string()])
            .stdin(Stdio::null())
            .status()
            .await
            .with_context(|| format!("运行 {}", isready.display()))?
            .success();
        if ok {
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("等了 {} 秒 PostgreSQL 还没准备好", timeout.as_secs());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// 以超级用户在 `db` 里执行一段 SQL（从标准输入喂给 psql，密码不出现在命令行参数里）。
pub async fn psql(state: &State, superuser_password: &str, db: &str, sql: &str) -> Result<()> {
    let program = state.pg_tool("psql");
    let mut child = Command::new(&program)
        .args(["-X", "-q", "-v", "ON_ERROR_STOP=1", "-h", "127.0.0.1", "-p"])
        .arg(state.pg_port.to_string())
        .args(["-U", "postgres", "-d", db])
        .env("PGPASSWORD", superuser_password)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("运行 {}", program.display()))?;
    let mut stdin = child.stdin.take().context("psql 没有标准输入")?;
    stdin.write_all(sql.as_bytes()).await?;
    drop(stdin);
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        e.read_to_string(&mut err).await?;
    }
    let status = child.wait().await?;
    if !status.success() {
        bail!("psql 失败（{status}）：{}", err.trim());
    }
    Ok(())
}

/// tcms 子进程要的环境变量：数据库（来自 secrets.env 的 `TCMS_DATABASE_URL`）、上下文仓库。
pub fn tcms_command(home: &Home, state: &State, env: &[(String, String)]) -> Command {
    let mut cmd = Command::new(&state.tcms);
    cmd.envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .env("TCMS_REPO", home.context_repo())
        .current_dir(&home.root)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    cmd
}

pub fn tcms_addr(state: &State) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], state.tcms_port))
}

/// 把上下文仓库同步进索引（人在仓库里直接改过时，启动时同步一次），再起 `tcms serve`。
pub async fn spawn_tcms(home: &Home, state: &State, env: &[(String, String)]) -> Result<Child> {
    let status = tcms_command(home, state, env)
        .arg("reindex")
        .status()
        .await
        .with_context(|| format!("运行 {} reindex", state.tcms.display()))?;
    if !status.success() {
        bail!("tcms reindex 失败（{status}）");
    }
    tcms_command(home, state, env)
        .args(["serve", "--listen", &tcms_addr(state).to_string()])
        .spawn()
        .with_context(|| format!("启动 {} serve", state.tcms.display()))
}

/// 起 `ip serve`：就是这个程序自己，配置是 `<home>/ip.yaml`，工作目录是 `<home>`。
pub fn spawn_ip(home: &Home, state: &State, env: &[(String, String)]) -> Result<Child> {
    let exe = std::env::current_exe().context("找不到 ip 自己的路径")?;
    Command::new(&exe)
        .arg("serve")
        .arg("--config")
        .arg(home.config_path())
        .arg("--export-context")
        .arg(home.context_repo())
        .args(["--addr", &state.ip_addr.to_string()])
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .current_dir(&home.root)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("启动 {} serve", exe.display()))
}

/// 等一个 HTTP 服务的 `path` 回 200；进程中途退出就报错。
pub async fn wait_http(child: &mut Child, addr: SocketAddr, path: &str, what: &str, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            bail!("{what} 启动失败（{status}）");
        }
        if http_ok(addr, path).await {
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("等了 {} 秒 {what} 还没起来（{addr}{path}）", timeout.as_secs());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// `GET path` 回 200 就算好。只连本机，不走代理。
pub async fn http_ok(addr: SocketAddr, path: &str) -> bool {
    let attempt = async {
        let mut s = tokio::net::TcpStream::connect(addr).await.ok()?;
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        s.write_all(req.as_bytes()).await.ok()?;
        let mut buf = vec![0u8; 64];
        let n = s.read(&mut buf).await.ok()?;
        let head = String::from_utf8_lossy(&buf[..n]).to_string();
        Some(head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200"))
    };
    tokio::time::timeout(Duration::from_secs(3), attempt)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

/// 发信号让子进程自己收尾，等 `grace`，还不退就杀掉。
pub async fn stop(child: &mut Child, signal: Signal, grace: Duration, what: &str) -> Option<ExitStatus> {
    if let Ok(Some(status)) = child.try_wait() {
        return Some(status);
    }
    if let Some(pid) = child.id().and_then(|p| i32::try_from(p).ok()) {
        let _ = nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), signal);
    }
    match tokio::time::timeout(grace, child.wait()).await {
        Ok(status) => status.ok(),
        Err(_) => {
            tracing::warn!("{what} {} 秒内没有退出，强制结束", grace.as_secs());
            let _ = child.kill().await;
            child.wait().await.ok()
        }
    }
}

/// `program --version` 能不能跑，跑出来的第一行是什么。
pub async fn version(program: &Path) -> Result<String> {
    let out = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .await
        .with_context(|| format!("运行 {} --version", program.display()))?;
    if !out.status.success() {
        bail!("{} --version 失败（{}）", program.display(), out.status);
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string())
}

/// 从 `postgres (PostgreSQL) 17.2` 这样的一行里取主版本号。
pub fn pg_major(version_line: &str) -> Option<u32> {
    let mut words = version_line.split_whitespace();
    words.find(|w| *w == "(PostgreSQL)")?;
    let v = words.next()?;
    let digits: String = v.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_postgres_versions() {
        assert_eq!(pg_major("postgres (PostgreSQL) 17.2"), Some(17));
        assert_eq!(pg_major("postgres (PostgreSQL) 16.6 (Ubuntu 16.6-1)"), Some(16));
        assert_eq!(pg_major("别的程序 1.0"), None);
        assert_eq!(pg_major("postgres (PostgreSQL) 18beta1"), Some(18));
        assert_eq!(pg_major("postgres (PostgreSQL) 14.0"), Some(14));
    }
}
