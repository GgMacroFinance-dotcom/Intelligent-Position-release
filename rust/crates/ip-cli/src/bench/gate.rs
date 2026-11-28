//! 模型端点排队的基准（`docs/ip/m2-spec.md` D-47，backlog F-23 ④）：员工每调一次模型都先过这里，算在热路径上。
//!
//! 量两样：
//! - 没满时拿位置、还位置（平时每次调模型都只走这一段）：单线程 20 万次，取 5 次的中位数；
//! - 满了时放行一位的开销：上限 16，500 位员工（重要度各不相同）各排 10 次队，拿到位置马上还。
//!   每放行一位都要按重要度挑下一位、拼排队快照、推一次事件；有一个订阅者在收事件。

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use ip_core::AgentId;
use ip_runtime::RuntimeEvent;
use ip_runtime::gate::{Gate, Importance, STARVE_AFTER};
use serde::Serialize;
use tokio::sync::broadcast;

use super::{median, round1};

const FAST_OPS: usize = 200_000;
const FAST_ROUNDS: usize = 5;
/// 没满时拿一次、还一次的中位数上限（纳秒）。开发机上实测见 README。
const TARGET_FAST_NS: f64 = 2_000.0;

const CAPACITY: usize = 16;
const AGENTS: usize = 500;
const ROUNDS_PER_AGENT: usize = 10;
/// 满了时每放行一位的平均开销上限（微秒）。一次模型调用要几秒，这点开销可以忽略。
const TARGET_ADMIT_US: f64 = 500.0;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    benchmark: &'static str,
    fast_ops: usize,
    fast_p50_ns: f64,
    target_fast_ns: f64,
    capacity: usize,
    agents: usize,
    admissions: usize,
    events: usize,
    admit_mean_us: f64,
    target_admit_us: f64,
    pass: bool,
}

pub fn run(check: bool) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let report = runtime.block_on(measure());
    println!("{}", serde_json::to_string(&report)?);
    if check && !report.pass {
        anyhow::bail!("gate benchmark missed its targets");
    }
    Ok(())
}

fn gate(importance: HashMap<AgentId, f64>, events: broadcast::Sender<RuntimeEvent>) -> Arc<Gate> {
    let table = Arc::new(Importance::default());
    table.replace(importance);
    Arc::new(Gate::new("bench", CAPACITY, STARVE_AFTER, table, events))
}

async fn measure() -> Report {
    // 没满：拿了马上还。
    let (events, _keep) = broadcast::channel(1024);
    let fast = gate(HashMap::new(), events);
    let agent = AgentId::from("a");
    let mut samples = Vec::with_capacity(FAST_ROUNDS);
    for _ in 0..FAST_ROUNDS {
        let start = Instant::now();
        for _ in 0..FAST_OPS {
            let permit = fast.acquire(&agent, false).await;
            drop(std::hint::black_box(permit));
        }
        samples.push(start.elapsed().as_secs_f64() * 1e9 / FAST_OPS as f64);
    }
    let fast_p50_ns = round1(median(&samples));

    // 满了：500 位员工抢 16 个位置。
    let ids: Vec<AgentId> = (0..AGENTS).map(|i| AgentId::from(format!("agent-{i:03}"))).collect();
    let importance: HashMap<AgentId, f64> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), (i % 101) as f64 / 100.0))
        .collect();
    let (events, mut rx) = broadcast::channel(4096);
    let seen = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&seen);
    let subscriber = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(RuntimeEvent::ResourceContention { .. }) => {
                    counter.fetch_add(1, Ordering::Relaxed);
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
    });
    let busy = gate(importance, events);
    let start = Instant::now();
    let mut tasks = Vec::with_capacity(AGENTS);
    for id in ids {
        let busy = Arc::clone(&busy);
        tasks.push(tokio::spawn(async move {
            for _ in 0..ROUNDS_PER_AGENT {
                let permit = busy.acquire(&id, false).await;
                tokio::task::yield_now().await;
                drop(permit);
            }
        }));
    }
    for task in tasks {
        let _ = task.await;
    }
    let elapsed = start.elapsed();
    drop(busy);
    let _ = subscriber.await;
    let admissions = AGENTS * ROUNDS_PER_AGENT;
    let admit_mean_us = round1(elapsed.as_secs_f64() * 1e6 / admissions as f64);

    Report {
        benchmark: "gate",
        fast_ops: FAST_OPS,
        fast_p50_ns,
        target_fast_ns: TARGET_FAST_NS,
        capacity: CAPACITY,
        agents: AGENTS,
        admissions,
        events: seen.load(Ordering::Relaxed),
        admit_mean_us,
        target_admit_us: TARGET_ADMIT_US,
        pass: fast_p50_ns <= TARGET_FAST_NS && admit_mean_us <= TARGET_ADMIT_US,
    }
}
