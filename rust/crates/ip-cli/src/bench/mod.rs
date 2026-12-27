//! 性能基准。每个基准打印一行 JSON，`--check` 时未达标即以非零码退出，CI 用它拦性能回退。
//!
//! 目标值来自方案文档的"性能目标"表；新基准（并发 agent、搜索延迟等）按同样的格式加在这里。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use clap::{Args, ValueEnum};

mod agents;
mod approvals;
mod events;
mod gate;
mod hub;
mod notify;
mod progress;
mod relay;
mod store;
mod team;
use serde::Serialize;

/// 服务从启动到健康检查返回 200 的目标上限。
const TARGET_READY_MS: f64 = 100.0;
/// 服务空闲常驻内存的目标上限。
const TARGET_RSS_MB: f64 = 40.0;
/// 桌面版内核（`ip desktop`）从启动到健康检查返回 200 的目标上限：空目录要建两个库和一个 git 仓库
/// （`docs/ip/desktop.md` 第 9 节 C3）。
const TARGET_DESKTOP_READY_MS: f64 = 1000.0;
/// 桌面版内核空闲常驻内存的目标上限：多了团队上下文和它的检索索引。
const TARGET_DESKTOP_RSS_MB: f64 = 60.0;

#[derive(Args)]
pub struct BenchArgs {
    /// 要跑的基准。
    #[arg(value_enum, default_value = "startup")]
    which: Which,
    /// 启动测几次，取中位数。
    #[arg(long, default_value_t = 5)]
    runs: usize,
    /// 启动后等多少秒再读常驻内存。
    #[arg(long, default_value_t = 3)]
    settle_secs: u64,
    /// 未达标时以非零码退出。
    #[arg(long)]
    check: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Which {
    /// 启动时间和空闲常驻内存：`ip serve` 和桌面版的 `ip desktop`（空目录、已有数据各测一遍）。
    Startup,
    /// 识别并改写员工回复里的报告。
    Deliver,
    /// 5 万条消息的写入吞吐和全文搜索延迟，PostgreSQL 和 SQLite 各一遍。
    Store,
    /// 500 个常驻数字员工的内存和并发处理延迟。
    Agents,
    /// `/ws` 事件编号转发的吞吐和重连补发的耗时。
    Events,
    /// 每个运行时事件过一遍通知规则的吞吐，以及通知预览的耗时。
    Notify,
    /// 推送中转打开封条、拼好转给 APNs 的请求体的耗时。
    Relay,
    /// 每轮开头经 MCP 取一次团队上下文包，I.P. 这一侧的耗时。
    Team,
    /// 估一张员工进度表（`list_progress`）的耗时：纯估算，和从存储取数据再估。
    Progress,
    /// 模型端点排队：没满时拿位置、还位置的开销，和满了时按重要度放行一位的开销。
    Gate,
    /// 高危操作先问人：每次工具调用比对岗位规则的开销（D-67）。
    Approvals,
    /// 多节点：请求经总控转给节点多出来的耗时，和节点事件经总控转给控制台的吞吐（D-68）。
    Hub,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartupReport {
    benchmark: &'static str,
    ready_ms: Vec<f64>,
    median_ready_ms: f64,
    /// 只有 Linux 能读到（/proc），其他系统为 null。
    rss_mb: Option<f64>,
    target_ready_ms: f64,
    target_rss_mb: f64,
    desktop: DesktopReport,
    pass: bool,
}

/// `ip desktop` 那一半。`new` 是空目录第一次启动，`again` 是同一个目录再启动。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopReport {
    new_ready_ms: Vec<f64>,
    median_new_ready_ms: f64,
    again_ready_ms: Vec<f64>,
    median_again_ready_ms: f64,
    rss_mb: Option<f64>,
    target_ready_ms: f64,
    target_rss_mb: f64,
}

pub fn run(args: BenchArgs) -> anyhow::Result<()> {
    match args.which {
        Which::Deliver => {
            let reply = format!(
                "{}[详情](reports/cpi.md)，另见 `reports/ppi.md`。",
                "员工回复。".repeat(270)
            );
            let mut samples = Vec::new();
            for _ in 0..201 {
                let start = Instant::now();
                std::hint::black_box(ip_server::channels::report_delivery::benchmark_rewrite(&reply));
                samples.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            let ms = median(&samples);
            println!(
                "{}",
                serde_json::json!({"benchmark":"deliver","bytes":reply.len(),"median_ms":ms,"target_ms":1.0,"pass":ms<=1.0})
            );
            anyhow::ensure!(!args.check || ms <= 1.0, "报告改写基准超出 1 ms");
            Ok(())
        }
        Which::Startup => startup(&args),
        Which::Store => store::run(args.check),
        Which::Agents => agents::run(args.check),
        Which::Events => events::run(args.check),
        Which::Notify => notify::run(args.check),
        Which::Relay => relay::run(args.check),
        Which::Team => team::run(args.check),
        Which::Progress => progress::run(args.check),
        Which::Gate => gate::run(args.check),
        Which::Approvals => approvals::run(args.check),
        Which::Hub => hub::run(args.check),
    }
}

fn startup(args: &BenchArgs) -> anyhow::Result<()> {
    anyhow::ensure!(args.runs > 0, "--runs must be at least 1");
    let exe = std::env::current_exe()?;
    let mut ready_ms = Vec::with_capacity(args.runs);
    let mut rss_mb = None;
    for run in 0..args.runs {
        let started = Instant::now();
        let server = Server::spawn(&exe)?;
        server.wait_healthy(Duration::from_secs(10))?;
        ready_ms.push(round1(started.elapsed().as_secs_f64() * 1000.0));
        if run + 1 == args.runs {
            std::thread::sleep(Duration::from_secs(args.settle_secs));
            rss_mb = rss_mb_of(server.child.id());
        }
    }
    let median_ready_ms = median(&ready_ms);
    let desktop = desktop_startup(args, &exe)?;
    let pass = median_ready_ms <= TARGET_READY_MS
        && rss_mb.is_none_or(|rss| rss <= TARGET_RSS_MB)
        && desktop.median_new_ready_ms <= TARGET_DESKTOP_READY_MS
        && desktop.median_again_ready_ms <= TARGET_DESKTOP_READY_MS
        && desktop.rss_mb.is_none_or(|rss| rss <= TARGET_DESKTOP_RSS_MB);
    let report = StartupReport {
        benchmark: "startup",
        ready_ms,
        median_ready_ms,
        rss_mb,
        target_ready_ms: TARGET_READY_MS,
        target_rss_mb: TARGET_RSS_MB,
        desktop,
        pass,
    };
    println!("{}", serde_json::to_string(&report)?);
    if args.check && !pass {
        anyhow::bail!("startup benchmark missed its targets");
    }
    Ok(())
}

fn desktop_startup(args: &BenchArgs, exe: &std::path::Path) -> anyhow::Result<DesktopReport> {
    let root = std::env::temp_dir().join(format!("ip-bench-desktop-{}", std::process::id()));
    let (mut new_ready_ms, mut again_ready_ms, mut rss_mb) = (Vec::new(), Vec::new(), None);
    for run in 0..args.runs {
        let home = root.join(run.to_string());
        for samples in [&mut new_ready_ms, &mut again_ready_ms] {
            let started = Instant::now();
            let server = Server::spawn_desktop(exe, &home)?;
            server.wait_healthy(Duration::from_secs(10))?;
            samples.push(round1(started.elapsed().as_secs_f64() * 1000.0));
        }
        if run + 1 == args.runs {
            let server = Server::spawn_desktop(exe, &home)?;
            server.wait_healthy(Duration::from_secs(10))?;
            std::thread::sleep(Duration::from_secs(args.settle_secs));
            rss_mb = rss_mb_of(server.child.id());
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    Ok(DesktopReport {
        median_new_ready_ms: median(&new_ready_ms),
        new_ready_ms,
        median_again_ready_ms: median(&again_ready_ms),
        again_ready_ms,
        rss_mb,
        target_ready_ms: TARGET_DESKTOP_READY_MS,
        target_rss_mb: TARGET_DESKTOP_RSS_MB,
    })
}

/// 一个用 `ip serve --addr 127.0.0.1:0` 或 `ip desktop` 起的子进程，离开作用域时结束。
struct Server {
    child: Child,
    addr: SocketAddr,
}

impl Server {
    fn spawn(exe: &std::path::Path) -> anyhow::Result<Self> {
        let mut child = Command::new(exe)
            .args(["serve", "--addr", "127.0.0.1:0"])
            .env("RUST_LOG", "warn")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("server stdout missing"))?;
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line)?;
        let addr = line
            .trim()
            .strip_prefix(ip_server::LISTENING_PREFIX)
            .ok_or_else(|| anyhow::anyhow!("unexpected first line from server: {line:?}"))?
            .parse()?;
        Ok(Self { child, addr })
    }

    fn spawn_desktop(exe: &std::path::Path, home: &std::path::Path) -> anyhow::Result<Self> {
        let mut child = Command::new(exe)
            .arg("desktop")
            .arg("--home")
            .arg(home)
            .env("RUST_LOG", "warn")
            .env_remove(ip_server::desktop::MODEL_ENV)
            // 标准输入断开它就退出，管道要一直开着。
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("kernel stdout missing"))?;
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line)?;
        let ready: serde_json::Value = serde_json::from_str(&line)?;
        let port = ready["port"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("kernel did not start: {line}"))?;
        let addr = SocketAddr::from(([127, 0, 0, 1], u16::try_from(port)?));
        Ok(Self { child, addr })
    }

    fn wait_healthy(&self, timeout: Duration) -> anyhow::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            if healthz_ok(self.addr) {
                return Ok(());
            }
            anyhow::ensure!(
                Instant::now() < deadline,
                "server at {} not healthy within {timeout:?}",
                self.addr
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn healthz_ok(addr: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(200)) else {
        return false;
    };
    let request = b"GET /healthz HTTP/1.1\r\nHost: bench\r\nConnection: close\r\n\r\n";
    let mut response = String::new();
    stream.write_all(request).is_ok()
        && stream.read_to_string(&mut response).is_ok()
        && response.starts_with("HTTP/1.1 200")
}

/// 读 /proc/<pid>/status 里的 VmRSS，单位 MB。
pub(crate) fn rss_mb_of(pid: u32) -> Option<f64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let kb: f64 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(round1(kb / 1024.0))
}

pub(crate) fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

pub(crate) fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_picks_the_middle() {
        assert_eq!(median(&[5.0, 1.0, 3.0]), 3.0);
    }
}
