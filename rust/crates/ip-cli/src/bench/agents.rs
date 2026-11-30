//! 并发数字员工基准：常驻 500 个员工，测每个空闲员工占多少内存，
//! 再同时给每个员工发几条消息，测运行时自身带来的延迟（模型用按固定速度吐字的假模型）。
//! 整套连测 [`RUNS`] 次，并发开销取中位数和目标比。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ip_core::{Agent, Author, ModelSlot, Role, ThreadId};
use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn};
use ip_runtime::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};
use serde::Serialize;
use tokio::sync::broadcast::error::RecvError;

use super::{median, round1, rss_mb_of};

const AGENTS: usize = 500;
/// 每个员工收到的消息数（各在一个新对话里）。
const ROUNDS: usize = 3;
/// 假模型每 4 个字符一片，片间隔 2 毫秒；200 字的回复约 100 毫秒，接近真实模型的吐字速度。
const REPLY_CHARS: usize = 200;
const CHUNK_DELAY: Duration = Duration::from_millis(2);
/// 每个空闲员工的内存目标上限（KB）。方案文档的目标是 < 1 MB，这里收紧到 64 KB 防回退。
const TARGET_IDLE_KB_PER_AGENT: f64 = 64.0;
/// 500 个员工同时工作时，一轮比单独一轮多花时间的 p95 上限。
const TARGET_OVERHEAD_P95_MS: f64 = 80.0;
/// 连测几次。CI 的共享机器上单次的并发开销波动大（2026-11-30）：main 上最近测出过 11 到 73 毫秒，
/// Rust 代码和 main 一样的 PR 测出过 111 毫秒，只改了文字的 PR 测出过 145、205 毫秒，本机同一份代码是 3 到 15 毫秒。
/// 取中位数，一次偶然的慢不算失败，真的变慢了（三次里两次超）照样失败。
const RUNS: usize = 3;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    benchmark: &'static str,
    agents: usize,
    turns: usize,
    /// 单独一轮的耗时（基线）。
    solo_turn_ms: f64,
    idle_kb_per_agent: Option<f64>,
    wall_ms: f64,
    turns_per_sec: f64,
    turn_p50_ms: f64,
    turn_p95_ms: f64,
    turn_max_ms: f64,
    /// 并发时一轮比单独一轮多花的时间（p95），即运行时和存储在 500 个员工同时工作时的额外开销。
    /// 是下面几次的中位数；上面的单独一轮、吞吐、各分位数取自开销是中位数的那一次。
    overhead_p95_ms: f64,
    /// 每一次测出的并发开销 p95，按测的先后。
    overhead_p95_runs_ms: Vec<f64>,
    /// 从发出消息到这一轮完成，包含排队（每个员工依次处理自己的 3 条消息）。
    end_to_end_p95_ms: f64,
    rss_mb: Option<f64>,
    target_idle_kb_per_agent: f64,
    target_overhead_p95_ms: f64,
    pass: bool,
}

pub fn run(check: bool) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let mut runs = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        runs.push(runtime.block_on(measure())?);
    }
    let report = report(runs);
    println!("{}", serde_json::to_string(&report)?);
    if check && !report.pass {
        anyhow::bail!("agents benchmark missed its targets");
    }
    Ok(())
}

/// 一次测量的结果（毫秒、KB、MB）。
#[derive(Clone, Debug, PartialEq)]
struct Run {
    solo_ms: f64,
    idle_kb_per_agent: Option<f64>,
    wall_ms: f64,
    turn_p50_ms: f64,
    turn_p95_ms: f64,
    turn_max_ms: f64,
    overhead_p95_ms: f64,
    end_to_end_p95_ms: f64,
    rss_mb: Option<f64>,
}

/// 把几次测量合成一份报告：并发开销取中位数，其余数字取开销是中位数的那一次。
/// 空闲内存和进程内存只看第一次：后几次在同一个进程里，分配器会复用前一次放掉的内存，量出来偏小。
fn report(runs: Vec<Run>) -> Report {
    let overheads: Vec<f64> = runs.iter().map(|r| round1(r.overhead_p95_ms)).collect();
    let mut by_overhead = runs.clone();
    by_overhead.sort_by(|a, b| a.overhead_p95_ms.total_cmp(&b.overhead_p95_ms));
    let mid = &by_overhead[by_overhead.len() / 2];
    let first = &runs[0];
    let pass = first.idle_kb_per_agent.is_none_or(|kb| kb <= TARGET_IDLE_KB_PER_AGENT)
        && mid.overhead_p95_ms <= TARGET_OVERHEAD_P95_MS;
    Report {
        benchmark: "agents",
        agents: AGENTS,
        turns: AGENTS * ROUNDS,
        solo_turn_ms: round1(mid.solo_ms),
        idle_kb_per_agent: first.idle_kb_per_agent,
        wall_ms: round1(mid.wall_ms),
        turns_per_sec: ((AGENTS * ROUNDS) as f64 / (mid.wall_ms / 1000.0)).round(),
        turn_p50_ms: round1(mid.turn_p50_ms),
        turn_p95_ms: round1(mid.turn_p95_ms),
        turn_max_ms: round1(mid.turn_max_ms),
        overhead_p95_ms: round1(mid.overhead_p95_ms),
        overhead_p95_runs_ms: overheads,
        end_to_end_p95_ms: round1(mid.end_to_end_p95_ms),
        rss_mb: first.rss_mb,
        target_idle_kb_per_agent: TARGET_IDLE_KB_PER_AGENT,
        target_overhead_p95_ms: TARGET_OVERHEAD_P95_MS,
        pass,
    }
}

async fn measure() -> anyhow::Result<Run> {
    let dir = std::env::temp_dir().join(format!("ip-bench-agents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let store = ip_store::testing::TestDb::new().open().await;

    let reply: String = "宏观数据点评：本月通胀温和回升，"
        .chars()
        .cycle()
        .take(REPLY_CHARS)
        .collect();
    let model = ScriptedModel::new([ScriptedTurn::Text(reply)]).with_delay(CHUNK_DELAY);
    let mut models = ModelRegistry::new();
    models.insert("fake", Arc::new(model));
    let config = RuntimeConfig {
        event_capacity: 1 << 17,
        ..RuntimeConfig::default()
    };
    let runtime = Runtime::new(store, models, config);
    let role = Role {
        id: "macro".into(),
        name: Some("宏观研究员".into()),
        description: "撰写宏观研究报告。".into(),
        model: ModelSlot {
            default: "fake/m".into(),
            escalate: None,
        },
        budget_per_day_usd: None,
        coordinator: false,
        approve_completion: false,
        report_plan: false,
        spawn_sub_agents: false,
        max_sub_agents: None,
        squad_name: None,
    };

    // 先热身一个员工，让分配器、存储连接池、tokio 线程都就绪，避免把一次性开销算到每个员工头上。
    let mut events = runtime.subscribe();
    spawn(&runtime, &role, "warmup")?;
    // 单独跑一轮作为基线：没有其他员工竞争时一轮要多久（主要是假模型的吐字时间，含定时器精度）。
    let mut solo_ms = f64::MAX;
    for _ in 0..3 {
        runtime.send(&"warmup".into(), ThreadId::new(), human(), "热身").await?;
        solo_ms = solo_ms.min(wait_finished(&mut events, 1).await?[0].1);
    }

    tokio::time::sleep(Duration::from_millis(200)).await;
    let rss_before = rss_mb_of(std::process::id());
    for i in 0..AGENTS {
        spawn(&runtime, &role, &format!("a{i}"))?;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let rss_after = rss_mb_of(std::process::id());
    let idle_kb_per_agent = match (rss_before, rss_after) {
        (Some(b), Some(a)) => Some(round1((a - b).max(0.0) * 1024.0 / AGENTS as f64)),
        _ => None,
    };

    let started = Instant::now();
    let mut sent_at: HashMap<ThreadId, Instant> = HashMap::with_capacity(AGENTS * ROUNDS);
    for _ in 0..ROUNDS {
        for i in 0..AGENTS {
            let thread = ThreadId::new();
            sent_at.insert(thread.clone(), Instant::now());
            runtime
                .send(&format!("a{i}").into(), thread, human(), "点评本月 CPI")
                .await?;
        }
    }
    let finished = wait_finished(&mut events, AGENTS * ROUNDS).await?;
    let wall_ms = started.elapsed().as_secs_f64() * 1000.0;

    // 一轮耗时：员工开始处理到处理完（不含在收件箱里排队的时间）；排队另算，含在“发出到完成”里。
    let mut turn_ms: Vec<f64> = finished.iter().map(|(_, ms, _)| *ms).collect();
    let mut e2e_ms: Vec<f64> = finished
        .iter()
        .filter_map(|(thread, _, end)| {
            sent_at
                .get(thread)
                .map(|s| end.duration_since(*s).as_secs_f64() * 1000.0)
        })
        .collect();
    anyhow::ensure!(
        e2e_ms.len() == AGENTS * ROUNDS,
        "有 {} 轮没有完成",
        AGENTS * ROUNDS - e2e_ms.len()
    );
    turn_ms.sort_by(f64::total_cmp);
    e2e_ms.sort_by(f64::total_cmp);
    let p95 = percentile95(&turn_ms);
    let max = *turn_ms.last().unwrap_or(&0.0);
    let rss_mb = rss_mb_of(std::process::id());
    runtime.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);

    Ok(Run {
        solo_ms,
        idle_kb_per_agent,
        wall_ms,
        turn_p50_ms: median(&turn_ms),
        turn_p95_ms: p95,
        turn_max_ms: max,
        overhead_p95_ms: (p95 - solo_ms).max(0.0),
        end_to_end_p95_ms: percentile95(&e2e_ms),
        rss_mb,
    })
}

fn percentile95(sorted: &[f64]) -> f64 {
    sorted[(sorted.len() * 95).div_ceil(100).saturating_sub(1)]
}

fn spawn(runtime: &Runtime, role: &Role, id: &str) -> anyhow::Result<()> {
    let agent = Agent {
        id: id.into(),
        role: role.id.clone(),
        name: id.into(),
        celestial_style: None,
        ..Default::default()
    };
    runtime.spawn_agent(AgentSetup {
        agent,
        role: role.clone(),
        toolbox: None,
        mcp: None,
        data: None,
        engine: None,
    })?;
    Ok(())
}

fn human() -> Author {
    Author::human("bench")
}

/// 等 `n` 轮结束，返回每轮的对话、处理耗时（毫秒）和收到结束事件的时刻。事件丢失（订阅跟不上）视为失败。
async fn wait_finished(
    events: &mut tokio::sync::broadcast::Receiver<RuntimeEvent>,
    n: usize,
) -> anyhow::Result<Vec<(ThreadId, f64, Instant)>> {
    let mut done = Vec::with_capacity(n);
    while done.len() < n {
        match tokio::time::timeout(Duration::from_secs(60), events.recv()).await {
            Err(_) => anyhow::bail!("60 秒内只完成了 {}/{n} 轮", done.len()),
            Ok(Err(RecvError::Lagged(k))) => anyhow::bail!("事件订阅落后，丢了 {k} 条"),
            Ok(Err(RecvError::Closed)) => anyhow::bail!("运行时已关闭"),
            Ok(Ok(RuntimeEvent::TurnFinished {
                thread_id, elapsed_ms, ..
            })) => {
                done.push((thread_id, elapsed_ms as f64, Instant::now()));
            }
            Ok(Ok(RuntimeEvent::TurnFailed { error, .. })) => anyhow::bail!("一轮失败：{error}"),
            Ok(Ok(_)) => {}
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(overhead: f64, idle_kb: f64) -> Run {
        Run {
            solo_ms: 156.0,
            idle_kb_per_agent: Some(idle_kb),
            wall_ms: 5000.0,
            turn_p50_ms: 170.0,
            turn_p95_ms: 156.0 + overhead,
            turn_max_ms: 400.0,
            overhead_p95_ms: overhead,
            end_to_end_p95_ms: 4500.0,
            rss_mb: Some(190.0 + overhead),
        }
    }

    /// 一次偶然的慢不算失败：开销取中位数，其余数字取那一次，几次的开销按先后都列出来。
    #[test]
    fn one_slow_run_does_not_fail_the_check() {
        let r = report(vec![run(205.0, 45.0), run(20.0, 30.0), run(60.0, 30.0)]);
        assert!(r.pass);
        assert_eq!(r.overhead_p95_ms, 60.0);
        assert_eq!(r.overhead_p95_runs_ms, [205.0, 20.0, 60.0]);
        assert_eq!(r.turn_p95_ms, 216.0);
        // 空闲内存和进程内存只看第一次。
        assert_eq!(r.idle_kb_per_agent, Some(45.0));
        assert_eq!(r.rss_mb, Some(395.0));
    }

    /// 三次里两次超就是真的变慢了。
    #[test]
    fn two_slow_runs_fail_the_check() {
        let r = report(vec![run(90.0, 45.0), run(10.0, 45.0), run(85.0, 45.0)]);
        assert!(!r.pass);
        assert_eq!(r.overhead_p95_ms, 85.0);
    }

    /// 第一次量出的空闲内存超了，开销再好也不过。
    #[test]
    fn idle_memory_over_target_fails() {
        let r = report(vec![run(10.0, 70.0), run(10.0, 20.0), run(10.0, 20.0)]);
        assert!(!r.pass);
    }
}
