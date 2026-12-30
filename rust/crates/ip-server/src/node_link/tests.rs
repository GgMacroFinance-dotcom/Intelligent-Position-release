//! 节点连总控的测试：测试里起一个假总控（只有 `/node`），直接按 [`HubFrame`]、[`NodeFrame`] 和节点说话。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message as AxMessage, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use ip_core::{Agent, ModelSlot, OrgSpec, Role};
use ip_models::{ModelRegistry, ScriptedModel, ScriptedTurn};
use ip_runtime::{AgentSetup, Runtime, RuntimeConfig};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::*;

/// 一帧最多等多久。
const WAIT: Duration = Duration::from_secs(10);

fn delays() -> Delays {
    Delays {
        first: Duration::from_millis(50),
        max: Duration::from_millis(200),
        // 比测试里看的窗口长得多：被拒后在窗口里不该再连。
        refused: Duration::from_secs(60),
        handshake: Duration::from_secs(2),
        welcome: Duration::from_secs(2),
        silent: Duration::from_secs(60),
        // 别的测试按顺序收帧，状态帧别插进来；报状态的测试自己调短。
        status_first: Duration::from_secs(600),
        status_every: Duration::from_secs(600),
    }
}

/// 假总控：只认一个节点令牌；带 `Origin` 的一律 403。连上的连接交给测试。
struct FakeHub {
    addr: std::net::SocketAddr,
    attempts: Arc<AtomicUsize>,
    conns: mpsc::UnboundedReceiver<WebSocket>,
}

#[derive(Clone)]
struct HubState {
    token: &'static str,
    attempts: Arc<AtomicUsize>,
    conns: mpsc::UnboundedSender<WebSocket>,
}

async fn node_socket(
    axum::extract::State(state): axum::extract::State<HubState>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    state.attempts.fetch_add(1, Ordering::SeqCst);
    if headers.contains_key("origin") {
        return StatusCode::FORBIDDEN.into_response();
    }
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
    if auth != Some(&format!("Bearer {}", state.token)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade.on_upgrade(move |socket| async move {
        let _ = state.conns.send(socket);
    })
}

impl FakeHub {
    async fn start(token: &'static str) -> Self {
        let (tx, conns) = mpsc::unbounded_channel();
        let attempts = Arc::new(AtomicUsize::new(0));
        let state = HubState {
            token,
            attempts: attempts.clone(),
            conns: tx,
        };
        let router = axum::Router::new()
            .route("/node", axum::routing::get(node_socket))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self { addr, attempts, conns }
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn attempts(&self) -> usize {
        self.attempts.load(Ordering::SeqCst)
    }

    /// 等节点连上来，收它的 `node_hello`。
    async fn accept(&mut self) -> (WebSocket, Value) {
        let mut ws = tokio::time::timeout(WAIT, self.conns.recv())
            .await
            .expect("节点没有连上来")
            .unwrap();
        let hello = next_json(&mut ws).await;
        (ws, hello)
    }
}

struct Node {
    _dir: tempfile::TempDir,
    app: App,
}

/// 一个节点：一个岗位、一个员工（小宏），模型是脚本，连到假总控。
async fn node(hub_url: &str, token: &str, max_scope: &str) -> Node {
    node_with(hub_url, token, max_scope, delays()).await
}

async fn node_with(hub_url: &str, token: &str, max_scope: &str, delays: Delays) -> Node {
    node_via(hub_url, token, max_scope, delays, None).await
}

async fn node_via(hub_url: &str, token: &str, max_scope: &str, delays: Delays, proxy: Option<WsConnector>) -> Node {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let mut models = ModelRegistry::new();
    models.insert(
        "fake",
        Arc::new(ScriptedModel::new(vec![ScriptedTurn::Text("CPI 同比上涨 0.3%".into())])),
    );
    let role = Role {
        id: "macro".into(),
        name: Some("宏观研究员".into()),
        description: "撰写宏观研报。".into(),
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
    let runtime = Runtime::new(store, models, RuntimeConfig::default());
    runtime
        .spawn_agent(AgentSetup {
            agent: Agent {
                id: "macro-1".into(),
                role: "macro".into(),
                name: "小宏".into(),
                celestial_style: None,
                ..Default::default()
            },
            role: role.clone(),
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    let config: NodeConfig = serde_json::from_value(json!({
        "hub_url": hub_url,
        "token_env": "IP_NODE_TOKEN",
        "max_scope": max_scope,
    }))
    .unwrap();
    let app = App::new(runtime, OrgSpec { roles: vec![role] }, None).with_node_link(NodeLink {
        config,
        token: token.into(),
    });
    let link = app.node_link.clone().unwrap();
    if proxy.is_some() {
        tokio::spawn(run(app.clone(), link, delays, proxy));
    } else {
        spawn_with(app.clone(), link, delays);
    }
    Node { _dir: dir, app }
}

async fn next_json(ws: &mut WebSocket) -> Value {
    loop {
        let msg = tokio::time::timeout(WAIT, ws.recv())
            .await
            .expect("等节点的帧超时")
            .expect("节点断开了")
            .unwrap();
        match msg {
            AxMessage::Text(text) => return serde_json::from_str(text.as_str()).unwrap(),
            AxMessage::Close(frame) => return json!({"type": "close", "frame": frame.map(|f| f.code)}),
            _ => {}
        }
    }
}

async fn send_json(ws: &mut WebSocket, value: Value) {
    ws.send(AxMessage::Text(value.to_string().into())).await.unwrap();
}

async fn welcome(ws: &mut WebSocket, resume_from: Option<u64>) {
    let mut frame = json!({"type": "welcome", "node_id": "node_1", "name": "北京一号", "hub_name": "总控"});
    if let Some(from) = resume_from {
        frame["resume_from"] = from.into();
    }
    send_json(ws, frame).await;
}

/// 转一个请求过去，等它的回复；中间收到的事件帧一并返回。
async fn call(ws: &mut WebSocket, call_id: u64, scope: &str, request: Value) -> (Value, Vec<Value>) {
    send_json(
        ws,
        json!({
            "type": "call",
            "call_id": call_id,
            "caller": {"name": "张三的手机", "scope": scope},
            "request": request,
        }),
    )
    .await;
    let mut events = Vec::new();
    loop {
        let frame = next_json(ws).await;
        if frame["type"] == "result" && frame["call_id"] == call_id {
            return (frame, events);
        }
        events.push(frame);
    }
}

async fn until_turn_finished(ws: &mut WebSocket, mut frames: Vec<Value>) -> Vec<Value> {
    while !frames.iter().any(|e| e["event"]["type"] == "turn_finished") {
        frames.push(next_json(ws).await);
    }
    frames
}

#[tokio::test]
async fn says_hello_runs_calls_and_pushes_events() {
    let mut hub = FakeHub::start("ipn_good").await;
    let node = node(&hub.url(), "ipn_good", "admin").await;
    let (mut ws, hello) = hub.accept().await;
    assert_eq!(hello["type"], "node_hello");
    assert_eq!(hello["protocol"], NODE_PROTOCOL);
    assert_eq!(hello["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(hello["epoch"], node.app.events.epoch());
    assert_eq!(hello["latest_seq"], 0);
    assert_eq!(hello["agents"], 1);
    assert_eq!(hello["hostname"].as_str(), hostname().await.as_deref());
    welcome(&mut ws, None).await;

    let (r, _) = call(&mut ws, 1, "admin", json!({"type": "list_agents"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"][0]["id"], "macro-1");

    // 设备、节点管理是总控的事，节点一律拒绝。
    let (r, _) = call(&mut ws, 2, "admin", json!({"type": "list_devices"})).await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("总控"), "{r}");

    // 节点不认识的请求（总控更新）：照样回错，总控不用等到超时。
    let (r, _) = call(&mut ws, 3, "admin", json!({"type": "no_such_request"})).await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("看不懂"), "{r}");

    // 发消息：回复之外，这一轮的事件按节点自己的序号推给总控。
    let (r, events) = call(
        &mut ws,
        4,
        "admin",
        json!({"type": "send", "agent_id": "macro-1", "text": "点评一下本月 CPI"}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"]["agent_id"], "macro-1");
    let events = until_turn_finished(&mut ws, events).await;
    let seqs: Vec<u64> = events.iter().map(|e| e["seq"].as_u64().unwrap()).collect();
    assert!(events.iter().all(|e| e["type"] == "event"), "{events:?}");
    assert_eq!(seqs, (1..=seqs.len() as u64).collect::<Vec<_>>());
    assert!(events.iter().any(|e| e["event"]["type"] == "message"), "{events:?}");

    // 服务关闭：节点主动断开，不再重连。
    node.app.close();
    loop {
        let frame = next_json(&mut ws).await;
        if frame["type"] == "close" {
            break;
        }
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(hub.attempts(), 1);
}

#[tokio::test]
async fn reports_host_status_after_welcome_and_then_periodically() {
    let mut hub = FakeHub::start("ipn_good").await;
    let delays = Delays {
        status_first: Duration::ZERO,
        status_every: Duration::from_millis(100),
        ..delays()
    };
    let _node = node_with(&hub.url(), "ipn_good", "admin", delays).await;
    let (mut ws, _) = hub.accept().await;
    welcome(&mut ws, None).await;
    for _ in 0..2 {
        let frame = next_json(&mut ws).await;
        assert_eq!(frame["type"], "status", "{frame}");
        let status = &frame["status"];
        assert!(status["at_ms"].as_i64().unwrap() > 0, "{frame}");
        // Windows 上还不量磁盘（`host_status`）。
        if cfg!(unix) {
            let (used, total) = (
                status["disk_used_bytes"].as_u64().unwrap(),
                status["disk_total_bytes"].as_u64().unwrap(),
            );
            assert!(total > 0 && used <= total, "{frame}");
        }
        if cfg!(target_os = "linux") {
            assert!(status["mem_total_bytes"].as_u64().unwrap() > 0, "{frame}");
        }
        assert!(status["cpu_percent"].as_u64().is_none_or(|c| c <= 100), "{frame}");
    }
}

#[tokio::test]
async fn forwards_its_alerts_to_the_hub() {
    let mut hub = FakeHub::start("ipn_good").await;
    let node = node(&hub.url(), "ipn_good", "admin").await;
    let (mut ws, _) = hub.accept().await;
    welcome(&mut ws, None).await;
    // 等节点进了收听循环再发
    tokio::time::sleep(Duration::from_millis(200)).await;
    node.app.notifier.alert(crate::notify::Alert {
        kind: crate::notify::AlertKind::Failed,
        level: crate::notify::AlertLevel::NeedsMe,
        title: "小宏 这一轮失败了".into(),
        body: "模型超时".into(),
        tag: "thread:t1".into(),
        thread_id: Some("t1".into()),
        role_id: Some("macro".into()),
        at_ms: 5,
        node: None,
    });
    let frame = next_json(&mut ws).await;
    assert_eq!(frame["type"], "alert", "{frame}");
    assert_eq!(frame["alert"]["title"], "小宏 这一轮失败了");
    assert_eq!(frame["alert"]["tag"], "thread:t1");
    node.app
        .notifier
        .send(crate::notify::Outgoing::Dismiss("thread:t1".into()));
    let frame = next_json(&mut ws).await;
    assert_eq!(frame, json!({"type": "dismiss", "tag": "thread:t1"}));
}

#[tokio::test]
async fn max_scope_daily_caps_admin_callers() {
    let mut hub = FakeHub::start("ipn_good").await;
    let _node = node(&hub.url(), "ipn_good", "daily").await;
    let (mut ws, _) = hub.accept().await;
    welcome(&mut ws, None).await;
    let (r, _) = call(&mut ws, 1, "admin", json!({"type": "save_rules", "spec": {}})).await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("日常"), "{r}");
    let (r, _) = call(&mut ws, 2, "admin", json!({"type": "list_agents"})).await;
    assert_eq!(r["ok"], true, "{r}");
}

#[tokio::test]
async fn reconnects_and_resumes_events() {
    let mut hub = FakeHub::start("ipn_good").await;
    let node = node(&hub.url(), "ipn_good", "admin").await;
    let (mut ws, hello) = hub.accept().await;
    let epoch = hello["epoch"].clone();
    welcome(&mut ws, None).await;
    let (r, events) = call(
        &mut ws,
        1,
        "admin",
        json!({"type": "send", "agent_id": "macro-1", "text": "第一轮"}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    let events = until_turn_finished(&mut ws, events).await;
    let last = events.last().unwrap()["seq"].as_u64().unwrap();
    assert!(last >= 2, "{events:?}");
    // 总控断了连接（比如总控重启）：节点很快重连，再发一次 hello。
    drop(ws);

    let (mut ws, hello) = hub.accept().await;
    assert_eq!(hello["epoch"], epoch);
    assert!(hello["latest_seq"].as_u64().unwrap() >= last, "{hello}");
    // 总控只收到了 1 号：从 1 号之后补。
    welcome(&mut ws, Some(1)).await;
    let mut replayed = Vec::new();
    for _ in 1..last {
        replayed.push(next_json(&mut ws).await);
    }
    assert_eq!(replayed, events[1..]);
    // 补完后照常转发。
    let (r, between) = call(&mut ws, 2, "admin", json!({"type": "list_agents"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(
        between.iter().all(|e| e["seq"].as_u64().unwrap() > last),
        "补过的事件不该再发：{between:?}"
    );
    drop(ws);

    // 总控要的那段节点没有（序号比节点的还新）：发 lagged，从现在起推。
    let (mut ws, _) = hub.accept().await;
    welcome(&mut ws, Some(node.app.events.latest() + 100)).await;
    assert_eq!(next_json(&mut ws).await, json!({"type": "lagged"}));
    let (r, _) = call(&mut ws, 3, "admin", json!({"type": "list_agents"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(hub.attempts(), 3);
}

/// 代理只连本测试的总控。第一次返回 503，后续记录 CONNECT 并转发。
async fn proxy_for(hub: &FakeHub) -> (WsConnector, mpsc::UnboundedReceiver<String>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://user:pass@{}", listener.local_addr().unwrap());
    let target = hub.addr;
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut first = true;
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut header = vec![];
            while !header.ends_with(b"\r\n\r\n") {
                header.push(socket.read_u8().await.unwrap());
            }
            if tx.send(String::from_utf8(header).unwrap()).is_err() {
                return;
            }
            if first {
                first = false;
                socket.write_all(b"HTTP/1.1 503 Unavailable\r\n\r\n").await.unwrap();
                continue;
            }
            let mut upstream = TcpStream::connect(target).await.unwrap();
            socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
            tokio::spawn(async move {
                let _ = tokio::io::copy_bidirectional(&mut socket, &mut upstream).await;
            });
        }
    });
    (WsConnector::with_proxy(&url, &url, ""), rx)
}

#[tokio::test]
async fn proxy_reconnects_after_refusal_and_hub_restart() {
    let mut hub = FakeHub::start("ipn_test").await;
    let (proxy, mut requests) = proxy_for(&hub).await;
    // 假总控没有 TLS，仅在测试中显式注入代理，不改进程环境。
    let node = node_via(&hub.url(), "ipn_test", "admin", delays(), Some(proxy)).await;
    let (mut ws, hello) = hub.accept().await;
    welcome(&mut ws, None).await;
    let (r, _) = call(&mut ws, 1, "admin", json!({"type": "list_agents"})).await;
    assert_eq!(r["ok"], true);
    ws.send(AxMessage::Close(Some(CloseFrame {
        code: 1001,
        reason: "总控在关".into(),
    })))
    .await
    .unwrap();

    let (mut ws, again) = hub.accept().await;
    assert_eq!(again["epoch"], hello["epoch"]);
    welcome(&mut ws, Some(0)).await;
    let (r, _) = call(&mut ws, 2, "admin", json!({"type": "list_agents"})).await;
    assert_eq!(r["ok"], true);
    assert_eq!(hub.attempts(), 2);
    for _ in 0..3 {
        let head = requests.try_recv().expect("首次失败、首次成功、重连都要经代理");
        assert!(head.starts_with(&format!("CONNECT {} HTTP/1.1\r\n", hub.addr)));
        assert!(head.contains("Proxy-Authorization: Basic "));
        assert!(!head.contains("ipn_test") && !head.contains("Bearer "));
    }
    node.app.close();
}

#[tokio::test]
async fn hub_401_through_proxy_still_uses_long_backoff() {
    let hub = FakeHub::start("ipn_good").await;
    let (proxy, mut requests) = proxy_for(&hub).await;
    let node = node_via(&hub.url(), "ipn_bad", "admin", delays(), Some(proxy)).await;
    // 第一次代理拒绝后应很快重试。第二次隧道成功，总控才会看到错误令牌。
    tokio::time::timeout(WAIT, async {
        while hub.attempts() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert_eq!(hub.attempts(), 1);
    assert!(requests.try_recv().is_ok());
    assert!(requests.try_recv().is_ok());
    assert!(requests.try_recv().is_err());
    node.app.close();
}

#[tokio::test]
async fn refused_or_revoked_tokens_do_not_hot_loop() {
    // 握手 401。
    let hub = FakeHub::start("ipn_good").await;
    let _bad = node(&hub.url(), "ipn_bad", "admin").await;

    // 连上后被吊销（4401），和协议版本不同（4426）。
    let mut revoked = FakeHub::start("ipn_good").await;
    let _revoked_node = node(&revoked.url(), "ipn_good", "admin").await;
    let (mut ws, _) = revoked.accept().await;
    welcome(&mut ws, None).await;
    ws.send(AxMessage::Close(Some(CloseFrame {
        code: CLOSE_REVOKED,
        reason: "已吊销".into(),
    })))
    .await
    .unwrap();

    let mut old = FakeHub::start("ipn_good").await;
    let _old_node = node(&old.url(), "ipn_good", "admin").await;
    let (mut old_ws, _) = old.accept().await;
    old_ws
        .send(AxMessage::Close(Some(CloseFrame {
            code: CLOSE_INCOMPATIBLE,
            reason: "总控的协议版本是 2".into(),
        })))
        .await
        .unwrap();

    // 普通重连 50 毫秒起；1.5 秒里没有再连，说明是按“被拒”的长间隔在等。
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(hub.attempts(), 1);
    assert_eq!(revoked.attempts(), 1);
    assert_eq!(old.attempts(), 1);
}

#[test]
fn backoff_and_close_codes() {
    assert!(matches!(
        closed(
            Some(tungstenite::protocol::CloseFrame {
                code: CLOSE_REVOKED.into(),
                reason: "".into()
            }),
            true
        ),
        Outcome::Refused
    ));
    assert!(matches!(closed(None, true), Outcome::Dropped { welcomed: true, .. }));
    assert_eq!(minutes(Duration::from_secs(600)), " 10 分钟");
    assert_eq!(minutes(Duration::from_secs(5)), " 5 秒");
    let d = Delays::default();
    assert_eq!(
        (d.first, d.max, d.refused),
        (
            Duration::from_secs(1),
            Duration::from_secs(30),
            Duration::from_secs(600)
        )
    );
}
