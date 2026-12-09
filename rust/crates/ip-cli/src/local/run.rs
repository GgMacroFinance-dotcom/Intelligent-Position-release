//! `ip local run`：在前台看护本机运行环境的三个进程（`docs/ip/local-runtime.md` 第 5 节）。
//!
//! 起的顺序：PostgreSQL → tcms（先 reindex）→ ip serve。模型的 key 没填时 ip serve 先不起，每 10 秒看一次
//! secrets.env，填上就起，不会因为缺 key 一直崩溃重启。
//!
//! 任何一个进程意外退出，就按相反的顺序停掉其余的，自己以非零退出码退出，交给系统的服务管理
//! （systemd、launchd）过几秒重启整套。收到 SIGTERM、SIGINT 时按同样的顺序正常停下，退出码为 0。

use std::process::ExitStatus;
use std::time::Duration;

use anyhow::{Result, bail};
use nix::sys::signal::Signal;
use tokio::process::Child;
use tokio::signal::unix::{SignalKind, signal};

use super::home::Home;
use super::procs;

const KEY_POLL: Duration = Duration::from_secs(10);

pub async fn run(home: Home) -> Result<()> {
    let state = home.state()?;
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;

    tracing::info!(home = %home.root.display(), "本机运行环境启动");
    let mut pg = procs::spawn_postgres(&home, &state)?;
    if let Err(e) = procs::wait_postgres(&state, &mut pg, Duration::from_secs(120)).await {
        procs::stop(&mut pg, Signal::SIGINT, Duration::from_secs(30), "PostgreSQL").await;
        return Err(e);
    }
    tracing::info!(port = state.pg_port, "PostgreSQL 已就绪");

    let env = home.child_env()?;
    let mut tcms = match start_tcms(&home, &state, &env).await {
        Ok(c) => c,
        Err(e) => {
            procs::stop(&mut pg, Signal::SIGINT, Duration::from_secs(30), "PostgreSQL").await;
            return Err(e);
        }
    };
    tracing::info!(addr = %procs::tcms_addr(&state), "团队上下文系统已就绪");

    let mut ip: Option<Child> = None;
    let mut last_missing: Option<Vec<String>> = None;
    let outcome: Result<()> = loop {
        if ip.is_none() {
            match missing_env(&home) {
                Ok(missing) if missing.is_empty() => match procs::spawn_ip(&home, &state, &home.child_env()?) {
                    Ok(child) => {
                        tracing::info!(console = %format!("http://{}/", state.ip_addr), "I.P. 已启动");
                        ip = Some(child);
                    }
                    Err(e) => break Err(e),
                },
                Ok(missing) => {
                    if last_missing.as_ref() != Some(&missing) {
                        tracing::warn!(
                            "等密钥：{} 还没设置。写进 {} 后几秒内自动启动 I.P.",
                            missing.join("、"),
                            home.secrets_path().display()
                        );
                        last_missing = Some(missing);
                    }
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    if last_missing.as_ref().is_none_or(|m| m.first() != Some(&msg)) {
                        tracing::error!("读配置失败，修好以后自动启动 I.P.：{msg}");
                        last_missing = Some(vec![msg]);
                    }
                }
            }
        }
        tokio::select! {
            _ = sigterm.recv() => break Ok(()),
            _ = sigint.recv() => break Ok(()),
            s = pg.wait() => break Err(exited("PostgreSQL", s)),
            s = tcms.wait() => break Err(exited("团队上下文系统（tcms serve）", s)),
            s = wait_opt(&mut ip) => break Err(exited("I.P.（ip serve）", s)),
            () = tokio::time::sleep(KEY_POLL), if ip.is_none() => {}
        }
    };

    tracing::info!("正在停止本机运行环境");
    if let Some(mut child) = ip {
        procs::stop(&mut child, Signal::SIGTERM, Duration::from_secs(60), "I.P.").await;
    }
    procs::stop(&mut tcms, Signal::SIGTERM, Duration::from_secs(15), "tcms").await;
    procs::stop(&mut pg, Signal::SIGINT, Duration::from_secs(60), "PostgreSQL").await;
    tracing::info!("本机运行环境已停止");
    outcome
}

async fn start_tcms(home: &Home, state: &super::home::State, env: &[(String, String)]) -> Result<Child> {
    let mut tcms = procs::spawn_tcms(home, state, env).await?;
    if let Err(e) = procs::wait_http(
        &mut tcms,
        procs::tcms_addr(state),
        "/healthz",
        "团队上下文系统",
        Duration::from_secs(60),
    )
    .await
    {
        procs::stop(&mut tcms, Signal::SIGTERM, Duration::from_secs(15), "tcms").await;
        return Err(e);
    }
    Ok(tcms)
}

async fn wait_opt(child: &mut Option<Child>) -> std::io::Result<ExitStatus> {
    match child {
        Some(c) => c.wait().await,
        None => std::future::pending().await,
    }
}

fn exited(what: &str, status: std::io::Result<ExitStatus>) -> anyhow::Error {
    match status {
        Ok(s) => anyhow::anyhow!("{what} 意外退出（{s}），整套停下，交给服务管理重启"),
        Err(e) => anyhow::anyhow!("等 {what} 时出错：{e}"),
    }
}

/// `ip serve` 启动必须有、现在还没有值的环境变量（本进程的环境和 secrets.env 都算）。
pub fn missing_env(home: &Home) -> Result<Vec<String>> {
    let config = ip_server::Config::load(&home.config_path()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let secrets = home.secrets()?;
    let has = |var: &str| {
        std::env::var(var).is_ok_and(|v| !v.is_empty()) || secrets.iter().any(|(k, v)| k == var && !v.is_empty())
    };
    let mut missing: Vec<String> = config.required_env().into_iter().filter(|v| !has(v)).collect();
    if !has("IP_DATABASE_URL") {
        missing.push("IP_DATABASE_URL".into());
    }
    if missing.iter().any(|v| v == "IP_DATABASE_URL") && home.secrets_path().exists() {
        // 数据库地址是 init 写的，没了说明 secrets.env 被改坏了，等也等不来。
        bail!("{} 里没有 IP_DATABASE_URL", home.secrets_path().display());
    }
    Ok(missing)
}
