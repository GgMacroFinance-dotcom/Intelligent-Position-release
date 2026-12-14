//! 多节点总控基准（`docs/ip/multi-node.md`，m2-spec D-68）：控制台发给节点的请求要经总控转一道，
//! 节点的事件也要经总控换序号、打上 `node` 再推给控制台，这两条都在热路径上。
//!
//! 在本进程里起一个总控和一个节点，各一个 PostgreSQL 临时 schema、同样 20 位员工；节点用真的
//! `/node` WebSocket 经本机回环连总控，控制台用真的 `/ws` 连总控。量两样：
//!
//! - 转发多出来的耗时：同一个请求（`list_agents`）发给总控自己和发给节点，中位数之差。
//! - `node: "*"`（第 3 步）多出来的耗时：同一个 `list_agents` 同时问总控自己和节点、合起来回，
//!   中位数比单发给节点多多少。两边是同时问的，应当接近单发给节点。
//! - 事件经总控转给控制台的吞吐：节点上一口气发 4000 个事件（在总控给每个节点的 5000 个突发额度里），
//!   到控制台全部收到用了多久。持续的速率另有每秒 1000 个的上限，那是有意的，不在这里量。

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use ip_core::{Agent, ModelSlot, OrgSpec, Role};
use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn};
use ip_runtime::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};
use ip_server::App;
use ip_server::config::{HubConfig, NodeConfig};
use ip_server::hub::Hub;
use ip_server::node_link::NodeLink;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::{median, round1};

/// 每边员工数：`list_agents` 回的东西不至于空着。
const AGENTS: usize = 20;
/// 先各发这么多次不计时，让连接池、分配器都就绪。
const WARMUP: usize = 50;
/// 计时的请求数（总控自己、节点各这么多，交替发）。
const ROUNDS: usize = 500;
/// 节点一口气发的事件数。要小于总控给每个节点的突发额度（5000）和运行时事件通道（4096）。
const EVENTS: usize = 4000;
/// 转发多出来的中位数耗时上限。开发机本机回环上实测约 0.03 毫秒（总控自己约 0.06、经节点约 0.09）；
/// 跨机房还要加一次网络往返，那不归这里管。5 毫秒是人感觉不到的量级，给 CI 的机器留了余量。
const TARGET_EXTRA_P50_MS: f64 = 5.0;
/// 事件经总控转给控制台的吞吐下限（个/秒）。开发机上实测 7 万到 40 万个/秒。持续速率本来就限在每秒
/// 1000 个，这里只防转发变得很慢。
const TARGET_EVENTS_PER_SEC: f64 = 10_000.0;
/// 任何一步等太久就算失败，免得 CI 卡住。
const WAIT: Duration = Duration::from_secs(30);

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    benchmark: &'static str,
    agents_per_host: usize,
    rounds: usize,
    local_p50_ms: f64,
    forwarded_p50_ms: f64,
    forwarded_p99_ms: f64,
    extra_p50_ms: f64,
    fanout_p50_ms: f64,
    fanout_extra_p50_ms: f64,
    events: usize,
    events_ms: f64,
    events_per_sec: f64,
    target_extra_p50_ms: f64,
    target_events_per_sec: f64,
    pass: bool,
}

pub fn run(check: bool) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let report = runtime.block_on(measure())?;
    println!("{}", serde_json::to_string(&report)?);
    if check && !report.pass {
        anyhow::bail!("hub benchmark missed its targets");
    }
    Ok(())
}

async fn measure() -> anyhow::Result<Report> {
    let role = role();

    // 总控：先生成加入码、换好节点令牌，再挂到 App 上。
    let hub_db = ip_store::testing::TestDb::new();
    let hub_store = hub_db.open().await;
    let hub = Hub::new(
        hub_store.clone(),
        &HubConfig {
            enabled: true,
            name: "总控".into(),
            public_url: None,
            call_timeout_secs: None,
        },
    );
    hub.load().await.map_err(anyhow::Error::msg)?;
    let now = now_ms();
    let invite = hub
        .invite("基准节点", Vec::new(), now)
        .await
        .map_err(anyhow::Error::msg)?;
    let joined = hub
        .claim(&invite.code, Some("bench"), now)
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let hub_app = App::new(runtime_with_agents(hub_store, &role)?, org(&role), None).with_hub(hub);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let router = ip_server::router(Some(hub_app.clone()));
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    // 节点：连 http://127.0.0.1（本机可以不用 https）。
    let node_db = ip_store::testing::TestDb::new();
    let node_store = node_db.open().await;
    let config: NodeConfig = serde_json::from_value(json!({
        "hub_url": format!("http://{addr}"),
        "token_env": "IP_NODE_TOKEN",
    }))?;
    let node_app = App::new(runtime_with_agents(node_store, &role)?, org(&role), None).with_node_link(NodeLink {
        config,
        token: joined.token,
    });
    node_app.start_node_link();

    let (mut console, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws")).await?;
    wait_online(&mut console, &joined.node_id).await?;

    // 转发多出来的耗时：交替发给总控自己和节点，机器的忽快忽慢两边一样摊到。
    let mut id = 1_000u64;
    let mut local = Vec::with_capacity(ROUNDS);
    let mut forwarded = Vec::with_capacity(ROUNDS);
    let mut fanned = Vec::with_capacity(ROUNDS);
    for round in 0..WARMUP + ROUNDS {
        id += 1;
        let ms = timed(&mut console, json!({"id": id, "type": "list_agents"}), AGENTS).await?;
        if round >= WARMUP {
            local.push(ms);
        }
        id += 1;
        let ms = timed(
            &mut console,
            json!({"id": id, "type": "list_agents", "node": joined.node_id}),
            AGENTS,
        )
        .await?;
        if round >= WARMUP {
            forwarded.push(ms);
        }
        id += 1;
        let ms = timed_fanout(&mut console, json!({"id": id, "type": "list_agents", "node": "*"})).await?;
        if round >= WARMUP {
            fanned.push(ms);
        }
    }
    let local_p50_ms = round3(median(&local));
    let forwarded_p50_ms = round3(median(&forwarded));
    let forwarded_p99_ms = round3(percentile(&forwarded, 0.99));
    let extra_p50_ms = round3((forwarded_p50_ms - local_p50_ms).max(0.0));
    let fanout_p50_ms = round3(median(&fanned));
    let fanout_extra_p50_ms = round3((fanout_p50_ms - forwarded_p50_ms).max(0.0));

    // 事件：在节点上发，等控制台从总控收齐。
    let started = Instant::now();
    for i in 0..EVENTS {
        node_app.runtime().publish(RuntimeEvent::Delta {
            agent_id: "a0".into(),
            thread_id: "01JD8Z6Q4M3K2N1P0R9S8T7V6W".into(),
            text: format!("10 月 CPI 同比 2.9%，第 {i} 段"),
        });
        if i % 256 == 255 {
            tokio::task::yield_now().await;
        }
    }
    let mut got = 0;
    let deadline = started + WAIT;
    while got < EVENTS {
        let frame = next_json(&mut console, deadline).await?;
        if frame["type"] == "event" && frame["node"] == joined.node_id.as_str() && frame["event"]["type"] == "delta" {
            got += 1;
        }
    }
    let events_ms = started.elapsed().as_secs_f64() * 1000.0;
    let events_per_sec = (EVENTS as f64 / (events_ms / 1000.0)).round();

    let _ = console.close(None).await;
    node_app.close();
    hub_app.close();
    node_app.shutdown().await;
    hub_app.shutdown().await;
    drop((hub_db, node_db));

    let pass = extra_p50_ms <= TARGET_EXTRA_P50_MS
        && fanout_extra_p50_ms <= TARGET_EXTRA_P50_MS
        && events_per_sec >= TARGET_EVENTS_PER_SEC;
    Ok(Report {
        benchmark: "hub",
        agents_per_host: AGENTS,
        rounds: ROUNDS,
        local_p50_ms,
        forwarded_p50_ms,
        forwarded_p99_ms,
        extra_p50_ms,
        fanout_p50_ms,
        fanout_extra_p50_ms,
        events: EVENTS,
        events_ms: round1(events_ms),
        events_per_sec,
        target_extra_p50_ms: TARGET_EXTRA_P50_MS,
        target_events_per_sec: TARGET_EVENTS_PER_SEC,
        pass,
    })
}

fn role() -> Role {
    Role {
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
    }
}

fn org(role: &Role) -> OrgSpec {
    OrgSpec {
        roles: vec![role.clone()],
    }
}

/// 一台主机的运行时：假模型、[`AGENTS`] 位员工。这个基准不跑模型。
fn runtime_with_agents(store: ip_store::Store, role: &Role) -> anyhow::Result<Runtime> {
    let mut models = ModelRegistry::new();
    models.insert("fake", Arc::new(ScriptedModel::new([ScriptedTurn::Text("好".into())])));
    let runtime = Runtime::new(store, models, RuntimeConfig::default());
    for i in 0..AGENTS {
        runtime.spawn_agent(AgentSetup {
            agent: Agent {
                id: format!("a{i}").into(),
                role: role.id.clone(),
                name: format!("员工{i}"),
                celestial_style: None,
                ..Default::default()
            },
            role: role.clone(),
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })?;
    }
    Ok(runtime)
}

/// 等节点在总控上显示为在线。
async fn wait_online(console: &mut Ws, node_id: &str) -> anyhow::Result<()> {
    let deadline = Instant::now() + WAIT;
    for id in 1u64.. {
        let reply = request(console, json!({"id": id, "type": "list_nodes"}), deadline).await?;
        let online = reply["data"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|n| n["id"] == node_id && n["state"] == "online"));
        if online {
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < deadline, "节点 {WAIT:?} 内没连上总控");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    unreachable!()
}

/// 发一个 `list_agents`，返回从发出到收到回复的毫秒数，顺便确认回了 `agents` 位员工。
async fn timed(console: &mut Ws, body: Value, agents: usize) -> anyhow::Result<f64> {
    let started = Instant::now();
    let reply = request(console, body, started + WAIT).await?;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    anyhow::ensure!(reply["ok"] == true, "请求失败：{reply}");
    let n = reply["data"].as_array().map_or(0, Vec::len);
    anyhow::ensure!(n == agents, "应该回 {agents} 位员工，回了 {n} 位：{reply}");
    Ok(ms)
}

/// 发一个 `node: "*"` 的 `list_agents`，返回毫秒数，顺便确认两边都回了 `AGENTS` 位员工。
async fn timed_fanout(console: &mut Ws, body: Value) -> anyhow::Result<f64> {
    let started = Instant::now();
    let reply = request(console, body, started + WAIT).await?;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    anyhow::ensure!(reply["ok"] == true, "请求失败：{reply}");
    let parts = reply["data"].as_array().map_or(&[][..], Vec::as_slice);
    anyhow::ensure!(parts.len() == 2, "应该回总控和节点两份：{reply}");
    for part in parts {
        let n = part["data"].as_array().map_or(0, Vec::len);
        anyhow::ensure!(
            part["ok"] == true && n == AGENTS,
            "{} 应该回 {AGENTS} 位员工：{reply}",
            part["node"]
        );
    }
    Ok(ms)
}

/// 发请求，跳过事件等别的帧，等到同一个 `id` 的回复。
async fn request(console: &mut Ws, body: Value, deadline: Instant) -> anyhow::Result<Value> {
    let id = body["id"].clone();
    console.send(Message::Text(body.to_string().into())).await?;
    loop {
        let frame = next_json(console, deadline).await?;
        if frame["type"] == "reply" && frame["id"] == id {
            return Ok(frame);
        }
    }
}

async fn next_json(console: &mut Ws, deadline: Instant) -> anyhow::Result<Value> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let msg = tokio::time::timeout(left, console.next())
            .await
            .map_err(|_| anyhow::anyhow!("等总控的回复超时"))?
            .ok_or_else(|| anyhow::anyhow!("总控断开了 /ws"))??;
        if let Message::Text(text) = msg {
            return Ok(serde_json::from_str(&text)?);
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn percentile(values: &[f64], p: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}
