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
    // 子进程设置了 kill_on_drop。先解析 TCMS 需要的环境，避免配置错误时
    // 跳过正常停库流程，导致 PostgreSQL 下次启动必须做崩溃恢复。
    let env = home.child_env()?;
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;

    tracing::info!(home = %home.root.display(), "本机运行环境启动");
    let mut pg = procs::spawn_postgres(&home, &state)?;
    if let Err(e) = procs::wait_postgres(&state, &mut pg, Duration::from_secs(120)).await {
        procs::stop(&mut pg, Signal::SIGINT, Duration::from_secs(30), "PostgreSQL").await;
        return Err(e);
    }
    tracing::info!(port = state.pg_port, "PostgreSQL 已就绪");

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
            match check_ip_env(&home) {
                Ok(env) if env.missing.is_empty() => match procs::spawn_ip(&home, &state, &env.vars) {
                    Ok(child) => {
                        tracing::info!(console = %format!("http://{}/", state.ip_addr), "I.P. 已启动");
                        ip = Some(child);
                    }
                    Err(e) => break Err(e),
                },
                Ok(IpEnv { missing, .. }) => {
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
    Ok(check_ip_env(home)?.missing)
}

struct IpEnv {
    missing: Vec<String>,
    vars: Vec<(String, String)>,
}

// 每轮重读一次。检查通过后直接把这份环境交给 ip serve，避免用户恰好
// 在检查与启动之间保存文件，第二次读取失败时跳过下面的子进程清理。
fn check_ip_env(home: &Home) -> Result<IpEnv> {
    let config = ip_server::Config::load(&home.config_path()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let vars = home.child_env()?;
    let has = |var: &str| {
        std::env::var(var).is_ok_and(|v| !v.is_empty()) || vars.iter().any(|(k, v)| k == var && !v.is_empty())
    };
    let mut missing: Vec<String> = config.required_env().into_iter().filter(|v| !has(v)).collect();
    if !has("IP_DATABASE_URL") {
        missing.push("IP_DATABASE_URL".into());
    }
    if missing.iter().any(|v| v == "IP_DATABASE_URL") && home.secrets_path().exists() {
        // 数据库地址是 init 写的，没了说明 secrets.env 被改坏了，等也等不来。
        bail!("{} 里没有 IP_DATABASE_URL", home.secrets_path().display());
    }
    Ok(IpEnv { missing, vars })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::home::{STATE_VERSION, State};

    #[test]
    fn key_poll_checks_and_passes_the_same_snapshot() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let home = Home::resolve(Some(temp.path().to_owned()))?;
        let key = "IP_LOCAL_TEST_MODEL_KEY";
        let config = include_str!("../../../../ip.example.yaml").replace("GLM_API_KEY", key);
        std::fs::write(home.config_path(), config)?;
        let db = "IP_DATABASE_URL=postgres://localhost/test";
        std::fs::write(home.secrets_path(), db)?;
        assert!(missing_env(&home)?.iter().any(|k| k == key));

        std::fs::write(home.secrets_path(), format!("{db}\n{key}=placeholder"))?;
        let checked = check_ip_env(&home)?;
        std::fs::write(home.secrets_path(), "incomplete line")?;
        assert!(checked.missing.is_empty());
        assert!(checked.vars.iter().any(|(k, v)| k == key && v == "placeholder"));
        assert!(check_ip_env(&home).is_err());
        std::fs::write(home.secrets_path(), format!("{db}\n{key}=updated"))?;
        assert!(
            check_ip_env(&home)?
                .vars
                .iter()
                .any(|(k, v)| k == key && v == "updated")
        );
        Ok(())
    }

    #[tokio::test]
    async fn malformed_secrets_fail_before_postgres_start() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let home = Home::resolve(Some(temp.path().to_owned()))?;
        home.save_state(&State {
            version: STATE_VERSION,
            pg_bin: temp.path().join("no-postgres"),
            pg_port: 54329,
            tcms: temp.path().join("no-tcms"),
            tcms_port: 7341,
            ip_addr: "127.0.0.1:7878".parse()?,
        })?;
        std::fs::write(home.secrets_path(), "bad line\n")?;
        let socket_dir = home.socket_dir();
        let error = run(home).await.unwrap_err();
        assert!(format!("{error:#}").contains("KEY=VALUE"), "{error:#}");
        assert!(!socket_dir.exists(), "不应进入 PostgreSQL 的启动流程");
        Ok(())
    }
}
