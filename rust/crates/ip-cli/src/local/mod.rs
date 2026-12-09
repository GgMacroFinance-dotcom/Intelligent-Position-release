//! `ip local`：把一台电脑变成完整的运行环境（`docs/ip/local-runtime.md`）。
//!
//! 装了内核（`ip`）和团队上下文系统（`tcms`）的电脑就是一个运行环境：PostgreSQL、tcms serve、ip serve
//! 三个进程都在这台电脑上，由 `ip local run` 看护，`ip local service install` 装成登录后自动起的后台服务。
//! 不要云主机，数据都在 `~/.ip`。

mod config_gen;
mod home;
mod init;
mod procs;
mod run;
mod service;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Subcommand;

pub use home::Home;

#[derive(Subcommand)]
pub enum LocalCommand {
    /// 初始化：建数据库、团队上下文仓库，给每个岗位发令牌，从示例配置生成 ip.yaml。每台电脑做一次。
    Init(init::InitArgs),
    /// 在前台运行（PostgreSQL、tcms、ip 三个进程），Ctrl-C 停止。后台服务跑的也是它。
    Run {
        #[arg(long)]
        home: Option<PathBuf>,
    },
    /// 看三个进程起没起来、还差哪个密钥、后台服务装没装。
    Status {
        #[arg(long)]
        home: Option<PathBuf>,
    },
    /// 后台服务：装、卸、重启。
    #[command(subcommand)]
    Service(service::ServiceCommand),
    /// 带上运行环境的数据库地址和密钥，运行一条 ip 或 tcms 命令，比如
    /// `ip local exec ip -- device pair --config ~/.ip/ip.yaml --name 手机`、`ip local exec tcms -- proposals`。
    Exec {
        #[arg(long)]
        home: Option<PathBuf>,
        /// 运行哪个程序。
        program: ExecProgram,
        /// 交给它的参数（写在 `--` 后面）。
        #[arg(last = true)]
        args: Vec<String>,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum ExecProgram {
    Ip,
    Tcms,
}

pub fn main(cmd: LocalCommand) -> Result<()> {
    match cmd {
        LocalCommand::Init(args) => runtime()?.block_on(init::run(args)),
        LocalCommand::Run { home } => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
                )
                .with_writer(std::io::stderr)
                .init();
            let home = Home::resolve(home)?;
            runtime()?.block_on(run::run(home))
        }
        LocalCommand::Status { home } => runtime()?.block_on(status(Home::resolve(home)?)),
        LocalCommand::Service(cmd) => service::run(cmd),
        LocalCommand::Exec { home, program, args } => exec(Home::resolve(home)?, program, &args),
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread().enable_all().build()?)
}

async fn status(home: Home) -> Result<()> {
    let state = home.state()?;
    let pg = std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], state.pg_port)),
        std::time::Duration::from_secs(1),
    )
    .is_ok();
    let tcms = procs::http_ok(procs::tcms_addr(&state), "/healthz").await;
    let ip = procs::http_ok(state.ip_addr, "/healthz").await;
    let mark = |ok: bool| if ok { "✓ 在运行" } else { "✗ 没在运行" };
    println!("本机运行环境 {}", home.root.display());
    println!("  PostgreSQL     127.0.0.1:{}  {}", state.pg_port, mark(pg));
    println!(
        "  团队上下文     http://{}/review  {}",
        procs::tcms_addr(&state),
        mark(tcms)
    );
    println!("  I.P. 控制台    http://{}/  {}", state.ip_addr, mark(ip));
    match run::missing_env(&home) {
        Ok(m) if m.is_empty() => {}
        Ok(m) => println!("  还差密钥：{}（写进 {}）", m.join("、"), home.secrets_path().display()),
        Err(e) => println!("  配置有问题：{e:#}"),
    }
    println!(
        "  后台服务       {}",
        if service::installed() {
            "已安装"
        } else {
            "没安装（ip local service install）"
        }
    );
    Ok(())
}

fn exec(home: Home, program: ExecProgram, args: &[String]) -> Result<()> {
    let state = home.state()?;
    let env = home.child_env()?;
    let mut cmd = match program {
        ExecProgram::Ip => std::process::Command::new(std::env::current_exe().context("找不到 ip 自己的路径")?),
        ExecProgram::Tcms => {
            let mut c = std::process::Command::new(&state.tcms);
            c.env("TCMS_REPO", home.context_repo());
            c
        }
    };
    let status = cmd.args(args).envs(env).status().context("运行命令")?;
    std::process::exit(status.code().unwrap_or(1));
}
