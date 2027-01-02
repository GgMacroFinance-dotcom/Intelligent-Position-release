//! `ip desktop`：桌面版的内核，由 App 拉起（`docs/ip/desktop.md` 4.1）。和 App 只靠标准输入输出说话：
//!
//! - 标准输出只写一行：就绪时是端口和令牌，起不来时是错误代码和给人看的话。别的都不写到那里。
//! - 标准输入断开就退出。App 正常退出时关掉它，App 崩溃、被强杀时系统替它关，所以不会留下没人管的内核。
//!   Windows 没有 SIGTERM，三个系统都只靠这一条。
//! - 日志写标准错误和 `logs/`，令牌和 key 不进日志。

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use clap::Subcommand;
use ip_server::desktop::{Given, Home, StartError, backup};
use serde::Serialize;
use tokio::sync::watch;
use tracing_subscriber::prelude::*;

/// 桌面版工作区的离线备份、校验与恢复/换机迁移子命令。
#[derive(Subcommand)]
pub enum DesktopAction {
    /// 完整备份工作区到 `.ipbak` 文件（不含模型 API key 和工具凭据，需要内核已退出）。
    Backup {
        /// 桌面版数据目录。
        #[arg(long)]
        home: PathBuf,
        /// 输出的 `.ipbak` 文件路径。
        #[arg(long)]
        out: PathBuf,
    },
    /// 校验一个 `.ipbak` 备份文件的完整性与版本兼容性，不修改任何工作区。
    Inspect {
        /// 要校验的 `.ipbak` 文件路径。
        file: PathBuf,
    },
    /// 从 `.ipbak` 恢复工作区或迁移到新电脑（恢复前自动备份现有工作区，需要内核已退出）。
    Restore {
        /// 目标桌面版数据目录（换机迁移时可以是新目录）。
        #[arg(long)]
        home: PathBuf,
        /// 要恢复的 `.ipbak` 文件路径。
        #[arg(long)]
        from: PathBuf,
    },
}

pub fn run_action(action: DesktopAction) -> anyhow::Result<()> {
    match action {
        DesktopAction::Backup { home, out } => {
            let locked = Home::open(&home).map_err(|e| {
                anyhow::anyhow!(
                    "{}（请先退出 OpenIP Partner，或在 App 的“设置 → 通用”里直接备份）",
                    e.message
                )
            })?;
            let manifest = backup::create_archive(locked.dir(), &out).map_err(anyhow::Error::msg)?;
            println!(
                "已备份工作区到 {}（{} 个文件，上下文 {} 个，工作目录 {} 个）。",
                out.display(),
                manifest.files.len(),
                manifest.context_files,
                manifest.data_files
            );
            println!("注意：备份不含系统安全存储里的模型 API key 和外部工具凭据，换机恢复后请在设置中重新填写。");
            Ok(())
        }
        DesktopAction::Inspect { file } => {
            let preview = backup::inspect_archive(&file).map_err(anyhow::Error::msg)?;
            println!("备份校验通过：{}", file.display());
            println!(
                "版本：{}，文件数：{}（上下文 {}，工作目录 {}），总大小：{} 字节",
                preview.desktop_version,
                preview.file_count,
                preview.context_files,
                preview.data_files,
                preview.total_bytes
            );
            for note in preview.notes {
                println!("提示：{note}");
            }
            Ok(())
        }
        DesktopAction::Restore { home, from } => {
            let locked = Home::open(&home).map_err(|e| {
                anyhow::anyhow!(
                    "{}（请先退出 OpenIP Partner，或在 App 的“设置 → 通用”里直接恢复）",
                    e.message
                )
            })?;
            let (preview, safety) = backup::restore_offline(&locked, &from).map_err(anyhow::Error::msg)?;
            println!(
                "已恢复工作区到 {}（{} 个文件，版本 {}）。",
                locked.dir().display(),
                preview.file_count,
                preview.desktop_version
            );
            println!("恢复前的原工作区已备份在：{}", safety.display());
            for note in preview.notes {
                println!("提示：{note}");
            }
            Ok(())
        }
    }
}

/// 日志每天一个文件，最多留几个。
const LOG_FILES: usize = 7;

pub fn run(home: PathBuf) -> anyhow::Result<()> {
    // 最先盯着标准输入：还没就绪时 App 没了，也要马上退。
    let mut parent = watch_stdin();
    let home = match Home::open(&home) {
        Ok(home) => home,
        Err(e) => fail(&e),
    };
    init_logging(&home);
    if let Ok(exe) = std::env::current_exe() {
        ip_server::attachment_text::use_subprocess(exe);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let result = runtime.block_on(async {
        let ready = std::cell::Cell::new(false);
        let kernel = ip_server::desktop::run(
            &home,
            Given::from_env(),
            |line| {
                print_line(line);
                ready.set(true);
            },
            stop(parent.clone()),
        );
        tokio::select! {
            result = kernel => result,
            // 就绪以前没有要收尾的：迁移在事务里，备份写完才改名，直接退。就绪以后由上面自己停下。
            () = async {
                let _ = parent.wait_for(|closed| *closed).await;
                if ready.get() {
                    std::future::pending::<()>().await;
                }
            } => Ok(()),
        }
    });
    if let Err(e) = result {
        tracing::error!("启动失败：{e}");
        fail(&e);
    }
    // 盯标准输入的线程还堵在读上，不等它。
    runtime.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}

/// App 关了标准输入，或者（在终端里直接跑时）收到 Ctrl-C、SIGTERM。
async fn stop(mut parent: watch::Receiver<bool>) {
    tokio::select! {
        _ = parent.wait_for(|closed| *closed) => tracing::info!("标准输入断开了：App 退出了"),
        () = ip_server::shutdown_signal() => tracing::info!("收到退出信号"),
    }
}

/// 单开一个线程读标准输入，读到头（或者出错）时把值置为 true。App 不往里写东西，写了也不看。
fn watch_stdin() -> watch::Receiver<bool> {
    let (closed, rx) = watch::channel(false);
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut buf = [0u8; 256];
        loop {
            match stdin.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        closed.send_replace(true);
    });
    rx
}

/// 往标准输出写约定的那一行。App 已经没了时写不出去，不管它：标准输入也会断，内核跟着退。
fn print_line(line: &impl Serialize) {
    if let Ok(text) = serde_json::to_string(line) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{text}");
        let _ = out.flush();
    }
}

fn fail(error: &StartError) -> ! {
    eprintln!("{error}");
    print_line(error);
    std::process::exit(1);
}

/// 标准错误和 `logs/ip.<日期>.log` 各一份。文件建不了时只写标准错误。
/// 直接写文件，不经后台线程：release 版 panic 就退出，后台线程里攒着的几行会丢，那几行正是要看的。
fn init_logging(home: &Home) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("ip")
        .filename_suffix("log")
        .max_log_files(LOG_FILES)
        .build(home.logs());
    let (file, problem) = match file {
        Ok(file) => (Some(file), None),
        Err(e) => (None, Some(e)),
    };
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(file.map(|f| tracing_subscriber::fmt::layer().with_ansi(false).with_writer(f)))
        .init();
    if let Some(e) = problem {
        tracing::warn!("日志文件建不了，只写标准错误：{e}");
    }
    std::panic::set_hook(Box::new(|info| tracing::error!("程序出错退出：{info}")));
}
