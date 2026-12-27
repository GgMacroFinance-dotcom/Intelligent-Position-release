//! 存储基准，两种后端各跑一遍、各打印一行（设了 `IP_TEST_BACKEND` 时只跑那一种）：写入 5 万条中英文消息，然后反复跑一组搜索；再量每轮对话都要做的“读岗位上下文”，
//! 和 2 万个任务时按对话找任务。

use std::time::Instant;

use ip_core::{Author, Message, ThreadId};
use ip_store::Store;
use ip_store::testing::{BACKEND_ENV, Backend, TestDb};
use serde::Serialize;

use super::{median, round1, rss_mb_of};

const MESSAGES: usize = 50_000;
const THREADS: usize = 300;
const PRODUCERS: usize = 64;
const SEARCH_ROUNDS: usize = 20;
/// 搜索 p95 的目标上限，来自方案文档的性能目标表。
const TARGET_SEARCH_P95_MS: f64 = 10.0;
const CONTEXT_READS: usize = 2_000;
/// 每轮对话开头读一次决策者笔记和岗位记忆摘要（各放满上限），p95 的目标上限。
/// 一轮对话至少有一次模型调用（秒级），5 毫秒以内可以忽略。开发机上实测 p50 约 0.3 毫秒，p95 约 1 毫秒。
const TARGET_CONTEXT_READ_P95_MS: f64 = 5.0;
/// 团队上下文的状态（`docs/ip/team-context.md` 第 3 节）：接了 TCMS 的员工每轮开头读一次这个对话的状态，
/// 手上的条目变了、或者追加了更新说明时写回。放多少个对话、量多少轮（每轮读一次、写一次），p95 的目标上限。
/// 和读岗位上下文一样，一轮至少有一次模型调用（秒级），5 毫秒以内可以忽略。
const TEAM_THREADS: usize = 1_000;
const TEAM_ROUNDS: usize = 2_000;
const TARGET_TEAM_STATE_P95_MS: f64 = 5.0;
/// 按对话找任务的基准里放多少个任务、每个派活对话派出几个。
const TASKS: usize = 20_000;
const TASKS_PER_ORIGIN: usize = 10;
const TASK_LOOKUPS: usize = 2_000;
/// 按执行对话找任务、按派活对话列任务（桌面外壳后端适配清单第 15 项），p95 的目标上限。
/// 员工的一轮失败、派活、任务回报、Slack 找绑定时都要查，走索引时与任务数无关。
const TARGET_TASK_LOOKUP_P95_MS: f64 = 3.0;

const SENTENCES: &[&str] = &[
    "请帮我整理一下本周的销售报表，周五前发给财务",
    "客户反馈合同第三条的付款周期需要调整",
    "招聘岗位的简历已经筛选完毕，约了五位候选人面试",
    "供应商发票金额和采购订单对不上，需要核对",
    "Please send the quarterly report to the finance team",
    "The deployment failed because the database migration timed out",
    "会议纪要：确定下季度预算，市场部增加两名人员",
    "报销单据缺少发票原件，退回申请人补充",
    "Customer asked for an invoice copy and the signed contract",
    "库存盘点发现三个仓库的数据不一致",
];

const QUERIES: &[&str] = &[
    "销售报表",
    "合同",
    "发票 核对",
    "report",
    "invoice contract",
    "面试",
    "预算",
    "盘",
    "不存在的词组",
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    benchmark: &'static str,
    /// `postgres`（ToB 主机）或 `sqlite`（桌面版）。目标值一样。
    backend: &'static str,
    messages: usize,
    insert_ms: f64,
    inserts_per_sec: f64,
    db_mb: f64,
    searches: usize,
    search_p50_ms: f64,
    search_p95_ms: f64,
    search_max_ms: f64,
    slowest_query: String,
    rss_mb: Option<f64>,
    target_search_p95_ms: f64,
    memory_scan_p95_ms: f64,
    /// `memory_search` 在一个岗位 2000 份对话记忆里找一次。
    memory_search_p95_ms: f64,
    context_reads: usize,
    context_read_p50_ms: f64,
    context_read_p95_ms: f64,
    target_context_read_p95_ms: f64,
    /// 读一次、写回一次一个对话的团队上下文状态（30 条手上的条目、5 段更新说明）。
    team_state_rounds: usize,
    team_state_p50_ms: f64,
    team_state_p95_ms: f64,
    target_team_state_p95_ms: f64,
    tasks: usize,
    task_lookups: usize,
    task_lookup_p50_ms: f64,
    task_lookup_p95_ms: f64,
    target_task_lookup_p95_ms: f64,
    pass: bool,
}

pub fn run(check: bool) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let backends = if std::env::var_os(BACKEND_ENV).is_some() {
        vec![Backend::from_env()]
    } else {
        vec![Backend::Postgres, Backend::Sqlite]
    };
    let mut pass = true;
    for backend in backends {
        let report = runtime.block_on(measure(backend))?;
        println!("{}", serde_json::to_string(&report)?);
        pass &= report.pass;
    }
    if check && !pass {
        anyhow::bail!("store benchmark missed its targets");
    }
    Ok(())
}

async fn measure(backend: Backend) -> anyhow::Result<Report> {
    // PostgreSQL 在 IP_TEST_DATABASE_URL 指向的库里建一个临时 schema，SQLite 在系统临时目录里建一个文件，跑完删掉。
    let db = TestDb::on(backend);
    let store = db.open().await;

    let started = Instant::now();
    let producers: Vec<_> = (0..PRODUCERS)
        .map(|producer| {
            let store = store.clone();
            tokio::spawn(async move {
                let mut i = producer;
                while i < MESSAGES {
                    store.append_message(synthetic(i)).await?;
                    i += PRODUCERS;
                }
                anyhow::Ok(())
            })
        })
        .collect();
    for producer in producers {
        producer.await??;
    }
    let insert_ms = started.elapsed().as_secs_f64() * 1000.0;
    // 长期运行的库由 autovacuum 更新统计信息；刚灌完 5 万条时手动做一次，量的是平稳状态。
    store.analyze().await?;

    let mut samples = Vec::new();
    let mut slowest = (0.0, String::new());
    for _ in 0..SEARCH_ROUNDS {
        for query in QUERIES {
            let started = Instant::now();
            store.search(query, None, 20).await?;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            if ms > slowest.0 {
                slowest = (ms, (*query).to_owned());
            }
            samples.push(ms);
        }
    }
    let p95 = p95_of(&samples);
    // 记忆提炼每轮先找“凉下来”的对话：在这个库上取最多 1000 个。
    let mut scan_samples = Vec::new();
    for _ in 0..200 {
        let started = Instant::now();
        store.threads_last_active_between(0, i64::MAX, 1_000).await?;
        scan_samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let memory_search_samples = memory_searches(&store).await?;
    let context_samples = context_reads(&store).await?;
    let context_p95 = p95_of(&context_samples);
    let team_samples = team_states(&store).await?;
    let team_p95 = p95_of(&team_samples);
    let task_samples = task_lookups(&store).await?;
    let task_p95 = p95_of(&task_samples);
    let db_bytes = u64::try_from(store.size_bytes().await?).unwrap_or(0);
    let rss_mb = rss_mb_of(std::process::id());
    drop(store);

    Ok(Report {
        benchmark: "store",
        backend: match backend {
            Backend::Postgres => "postgres",
            Backend::Sqlite => "sqlite",
        },
        messages: MESSAGES,
        insert_ms: round1(insert_ms),
        inserts_per_sec: (MESSAGES as f64 / (insert_ms / 1000.0)).round(),
        db_mb: round1(db_bytes as f64 / 1_048_576.0),
        searches: samples.len(),
        search_p50_ms: round2(median(&samples)),
        search_p95_ms: round2(p95),
        search_max_ms: round2(slowest.0),
        slowest_query: slowest.1,
        rss_mb,
        target_search_p95_ms: TARGET_SEARCH_P95_MS,
        memory_scan_p95_ms: round3(p95_of(&scan_samples)),
        memory_search_p95_ms: round3(p95_of(&memory_search_samples)),
        context_reads: context_samples.len(),
        context_read_p50_ms: round3(median(&context_samples)),
        context_read_p95_ms: round3(context_p95),
        target_context_read_p95_ms: TARGET_CONTEXT_READ_P95_MS,
        team_state_rounds: team_samples.len(),
        team_state_p50_ms: round3(median(&team_samples)),
        team_state_p95_ms: round3(team_p95),
        target_team_state_p95_ms: TARGET_TEAM_STATE_P95_MS,
        tasks: TASKS,
        task_lookups: task_samples.len(),
        task_lookup_p50_ms: round3(median(&task_samples)),
        task_lookup_p95_ms: round3(task_p95),
        target_task_lookup_p95_ms: TARGET_TASK_LOOKUP_P95_MS,
        pass: p95 <= TARGET_SEARCH_P95_MS
            && context_p95 <= TARGET_CONTEXT_READ_P95_MS
            && team_p95 <= TARGET_TEAM_STATE_P95_MS
            && task_p95 <= TARGET_TASK_LOOKUP_P95_MS,
    })
}

fn p95_of(samples: &[f64]) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[(sorted.len() * 95).div_ceil(100).saturating_sub(1)]
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// 一个岗位存 2000 份对话记忆（每份约 500 字），照 `memory_search` 的做法找一次。
async fn memory_searches(store: &Store) -> anyhow::Result<Vec<f64>> {
    use ip_store::{MemoryStatus, ThreadMemory};

    let role: ip_core::RoleId = "bench-memory".into();
    for i in 0..2_000_i64 {
        let sentence = SENTENCES[i as usize % SENTENCES.len()];
        store
            .put_thread_memory(ThreadMemory {
                role_id: role.clone(),
                thread_id: format!("bench-memory-{i}").into(),
                source_updated_ms: i,
                generated_ms: i,
                status: MemoryStatus::Ok,
                slug: Some(format!("第 {i} 次")),
                summary: Some(format!("{sentence}。").repeat(500 / (sentence.chars().count() + 1) + 1)),
                attempts: 0,
                retry_after_ms: None,
            })
            .await?;
    }
    let mut samples = Vec::new();
    for _ in 0..SEARCH_ROUNDS {
        for query in QUERIES {
            let started = Instant::now();
            let terms = ip_runtime::memory::search::terms(query);
            let memories = store.search_thread_memories(&role, &terms, 5).await?;
            let hits = ip_runtime::memory::search::search(&memories, &terms, 5);
            samples.push(started.elapsed().as_secs_f64() * 1000.0);
            std::hint::black_box(hits);
        }
    }
    Ok(samples)
}

/// 在装了 5 万条消息的库上，反复读一个岗位的决策者笔记和记忆摘要，两层都写满默认上限。
async fn context_reads(store: &Store) -> anyhow::Result<Vec<f64>> {
    use ip_runtime::memory::{self, Layer, MemoryConfig};

    let config = MemoryConfig {
        enabled: true,
        ..MemoryConfig::default()
    };
    let role = "macro-researcher".into();
    memory::put(store, Layer::Notes, &role, &"笔".repeat(config.notes_max_chars), 1).await?;
    memory::put(store, Layer::Summary, &role, &"忆".repeat(config.summary_max_chars), 2).await?;
    let mut samples = Vec::with_capacity(CONTEXT_READS);
    for _ in 0..CONTEXT_READS {
        let started = Instant::now();
        let extras = memory::load(store, &config, &role).await?;
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        anyhow::ensure!(extras.notes.is_some() && extras.summary.is_some(), "没读到岗位上下文");
    }
    Ok(samples)
}

/// 1000 个对话各存一份团队上下文状态，然后轮流读一个、改一下写回去（员工每轮开头做的事）。
async fn team_states(store: &Store) -> anyhow::Result<Vec<f64>> {
    let agent: ip_core::AgentId = "bench-team".into();
    let state = |round: usize| {
        let seen: Vec<_> = (0..30)
            .map(|i| serde_json::json!({"id": format!("ctx_01JDX4M6Q8{i:016}"), "revision": 1 + round % 3}))
            .collect();
        let updates: Vec<_> = (0..5)
            .map(|i| serde_json::json!({"after": format!("m{i}"), "text": "条目改了，新的全文。".repeat(200)}))
            .collect();
        serde_json::json!({"seen": seen, "updates": updates})
    };
    let thread = |i: usize| ThreadId::from(format!("bench-team-{i}"));
    for i in 0..TEAM_THREADS {
        store.put_team_thread(&agent, &thread(i), state(0), 1).await?;
    }
    let mut samples = Vec::with_capacity(TEAM_ROUNDS);
    for round in 0..TEAM_ROUNDS {
        let t = thread(round * 7 % TEAM_THREADS);
        let started = Instant::now();
        let got = store.team_thread(&agent, &t).await?;
        anyhow::ensure!(got.is_some_and(|v| v["seen"].is_array()), "没读到团队上下文状态");
        store.put_team_thread(&agent, &t, state(round + 1), 2).await?;
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    Ok(samples)
}

/// 写 2 万个任务，每个有自己的执行对话，每 10 个出自同一个派活对话；然后轮流按执行对话找任务、
/// 按派活对话列任务（`task_by_thread`、`tasks_from_thread`），各一半。
async fn task_lookups(store: &Store) -> anyhow::Result<Vec<f64>> {
    let producers: Vec<_> = (0..PRODUCERS)
        .map(|producer| {
            let store = store.clone();
            tokio::spawn(async move {
                let mut i = producer;
                while i < TASKS {
                    store.put_task(synthetic_task(i)).await?;
                    i += PRODUCERS;
                }
                anyhow::Ok(())
            })
        })
        .collect();
    for producer in producers {
        producer.await??;
    }
    store.analyze().await?;
    let mut samples = Vec::with_capacity(TASK_LOOKUPS);
    for n in 0..TASK_LOOKUPS {
        // 隔着跳着取，不总是同一个。
        let i = n * 7_919 % TASKS;
        let started = Instant::now();
        if n % 2 == 0 {
            let found = store.task_by_thread(&task_thread(i)).await?;
            anyhow::ensure!(found.is_some(), "没按对话找到任务 {i}");
        } else {
            let found = store.tasks_from_thread(&origin_thread(i)).await?;
            anyhow::ensure!(found.len() == TASKS_PER_ORIGIN, "派活对话列出的任务数不对");
        }
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    Ok(samples)
}

fn task_thread(i: usize) -> ThreadId {
    format!("bench-task-thread-{i}").into()
}

fn origin_thread(i: usize) -> ThreadId {
    format!("bench-origin-{}", i / TASKS_PER_ORIGIN).into()
}

fn synthetic_task(i: usize) -> ip_core::Task {
    let at = i64::try_from(i).unwrap_or(i64::MAX);
    ip_core::Task {
        id: format!("bench-task-{i:05}").into(),
        title: format!("{}（编号 {i}）", SENTENCES[i % SENTENCES.len()]),
        description: SENTENCES[(i * 7 + 3) % SENTENCES.len()].to_string(),
        status: if i.is_multiple_of(3) {
            ip_core::TaskStatus::Done
        } else {
            ip_core::TaskStatus::InProgress
        },
        role: Some("macro-researcher".into()),
        assignee: Some(format!("macro-{}", i % 8).into()),
        thread_id: Some(task_thread(i)),
        origin_thread_id: Some(origin_thread(i)),
        result: None,
        depth: 1,
        created_by: Author::human("bench"),
        created_at_ms: at,
        updated_at_ms: at,
        due_ms: None,
        blocked_since_ms: None,
        needs_approval: false,
    }
}

fn synthetic(i: usize) -> Message {
    let a = SENTENCES[i % SENTENCES.len()];
    let b = SENTENCES[(i * 7 + 3) % SENTENCES.len()];
    let thread = ThreadId::from(format!("thread-{}", i % THREADS));
    let mut message = Message::text(thread, Author::human("bench"), format!("{a}。{b}（编号 {i}）"));
    message.at_ms = i64::try_from(i).unwrap_or(i64::MAX);
    message
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}
