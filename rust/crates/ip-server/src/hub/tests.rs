//! 总控的测试：节点表和加入码；起一个总控，用假节点（tokio-tungstenite）和控制台走一遍转发和事件。

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use ip_models::ModelRegistry;
use ip_runtime::{Runtime, RuntimeConfig};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::registry::{INVITES_KEY, MAX_FAILED_JOINS, NODES_KEY};
use super::*;
use crate::devices::Scope;

fn config(public_url: Option<&str>, call_timeout_secs: Option<u64>) -> HubConfig {
    HubConfig {
        enabled: true,
        name: " 总控 ".into(),
        public_url: public_url.map(String::from),
        call_timeout_secs,
    }
}

async fn hub() -> (tempfile::TempDir, Hub) {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let hub = Hub::new(store, &config(Some("https://hub.example.com/"), None));
    hub.load().await.unwrap();
    (dir, hub)
}

fn labels(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| (*s).to_string()).collect()
}

#[tokio::test]
async fn joins_once_and_authenticates_by_token() {
    let (_dir, h) = hub().await;
    let invite = h
        .invite(" 北京节点 ", labels(&[" gpu ", "region=北京", "gpu"]), 1_000)
        .await
        .unwrap();
    assert!(invite.code.starts_with("ipj_") && invite.code.len() == 4 + 32);
    assert_eq!(invite.name, "北京节点");
    assert_eq!(invite.labels, ["gpu", "region=北京"]);
    assert_eq!(invite.expires_ms, 1_000 + JOIN_TTL_MS);
    assert_eq!(
        invite.command.as_deref(),
        Some(format!("ip node join https://hub.example.com {}", invite.code).as_str())
    );

    let joined = h.claim(&invite.code, Some("bj-1\n"), 2_000).await.unwrap();
    assert!(joined.token.starts_with("ipn_"));
    assert!(joined.node_id.starts_with("node_"));
    assert_eq!(joined.name, "北京节点");
    assert_eq!(joined.hub_name, "总控");
    let record = h.authenticate(&joined.token).await.unwrap().unwrap();
    assert_eq!(record.id, joined.node_id);
    assert_eq!(record.hostname.as_deref(), Some("bj-1"));
    assert!(h.authenticate("ipn_wrong").await.unwrap().is_none());
    assert!(h.authenticate("").await.unwrap().is_none());
    // 设备令牌的样子不行，哈希对得上也不行
    let as_device = joined.token.replacen("ipn_", "ipd_", 1);
    assert!(h.authenticate(&as_device).await.unwrap().is_none());
    // 只能用一次
    assert_eq!(
        h.claim(&invite.code, None, 3_000).await.unwrap_err(),
        JoinError::Invalid
    );

    // 库里只有哈希
    let nodes = h.store.setting(NODES_KEY).await.unwrap().unwrap().to_string();
    assert!(!nodes.contains(&joined.token));
    let invites = h.store.setting(INVITES_KEY).await.unwrap().unwrap().to_string();
    assert!(!invites.contains(&invite.code));
    assert!(!nodes.contains(&invite.code));

    // 重启后照样认得
    let again = Hub::new(h.store.clone(), &config(None, None));
    again.load().await.unwrap();
    assert_eq!(
        again.authenticate(&joined.token).await.unwrap().unwrap().name,
        "北京节点"
    );

    let list = h.list(2).await.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, LOCAL_NODE);
    assert!(list[0].is_hub);
    assert_eq!(list[0].name, "总控");
    assert_eq!(list[0].state, NodeState::Online);
    assert_eq!(list[0].agents, Some(2));
    assert_eq!(list[1].id, joined.node_id);
    assert_eq!(list[1].state, NodeState::Offline);
    assert_eq!(list[1].labels, ["gpu", "region=北京"]);
    assert_eq!(list_stored(&h.store).await.unwrap(), list[1..]);
}

#[tokio::test]
async fn codes_expire() {
    let (_dir, h) = hub().await;
    let invite = h.invite("节点", Vec::new(), 0).await.unwrap();
    assert_eq!(
        h.claim(&invite.code, None, JOIN_TTL_MS + 1).await.unwrap_err(),
        JoinError::Invalid
    );
}

#[tokio::test]
async fn too_many_wrong_codes_void_all_pending_codes() {
    let (_dir, h) = hub().await;
    let invite = h.invite("节点", Vec::new(), 0).await.unwrap();
    let wrong = format!("ipj_{}", uuid::Uuid::new_v4().simple());
    for _ in 0..MAX_FAILED_JOINS - 1 {
        assert_eq!(h.claim(&wrong, None, 10).await.unwrap_err(), JoinError::Invalid);
    }
    assert_eq!(h.claim("abc", None, 10).await.unwrap_err(), JoinError::TooManyAttempts);
    // 正确的码也作废了，要重新生成
    assert_eq!(
        h.claim(&invite.code, None, 20).await.unwrap_err(),
        JoinError::TooManyAttempts
    );
    assert_eq!(
        h.claim(&invite.code, None, 20 + JOIN_TTL_MS + 1).await.unwrap_err(),
        JoinError::Invalid
    );
}

#[tokio::test]
async fn the_cli_cannot_resurrect_a_used_code() {
    let (_dir, h) = hub().await;
    let store = h.store.clone();
    // CLI（另一个进程）生成的加入码，运行中的总控换得了
    let invite = create_invite(&store, "节点", Vec::new(), None, 0).await.unwrap();
    assert!(invite.command.is_none());
    let stale: Value = store.setting(INVITES_KEY).await.unwrap().unwrap();
    h.claim(&invite.code, None, 1).await.unwrap();
    // 另一个进程（ip node invite）拿着旧的加入码列表写回去
    store.put_setting(INVITES_KEY, stale).await.unwrap();
    assert_eq!(h.claim(&invite.code, None, 2).await.unwrap_err(), JoinError::Invalid);
}

#[tokio::test]
async fn invites_check_names_labels_and_the_public_url() {
    let (_dir, h) = hub().await;
    assert!(h.invite("  ", Vec::new(), 0).await.is_err());
    assert!(h.invite("a\nb", Vec::new(), 0).await.is_err());
    assert!(h.invite(&"长".repeat(41), Vec::new(), 0).await.is_err());
    assert!(h.invite(&"长".repeat(40), Vec::new(), 0).await.is_ok());
    assert!(h.invite("节点", labels(&[" "]), 0).await.is_err());
    assert!(h.invite("节点", labels(&["a\tb"]), 0).await.is_err());
    let many: Vec<String> = (0..17).map(|i| format!("l{i}")).collect();
    assert!(h.invite("节点", many.clone(), 0).await.is_err());
    assert!(h.invite("节点", many[..16].to_vec(), 0).await.is_ok());
    let store = h.store.clone();
    assert!(
        create_invite(&store, "节点", Vec::new(), Some("http://hub.example.com"), 0)
            .await
            .is_err()
    );
    let local = create_invite(&store, "节点", Vec::new(), Some("http://127.0.0.1:7878/"), 0)
        .await
        .unwrap();
    assert_eq!(
        local.command.unwrap(),
        format!("ip node join http://127.0.0.1:7878 {}", local.code)
    );
}

#[tokio::test]
async fn rename_labels_and_revoke() {
    let (_dir, h) = hub().await;
    let invite = h.invite("旧名字", Vec::new(), 0).await.unwrap();
    let joined = h.claim(&invite.code, None, 1).await.unwrap();
    let id = joined.node_id.clone();
    let mut frames = h.subscribe();

    let list = h.rename(&id, " 新名字 ", 0).await.unwrap();
    assert_eq!(list[1].name, "新名字");
    let ServerFrame::NodeChanged { node, removed } = frames.recv().await.unwrap() else {
        panic!("要 node_changed")
    };
    assert_eq!((node.name.as_str(), removed), ("新名字", false));
    assert!(h.rename(&id, "  ", 0).await.is_err());
    assert!(h.rename(&id, "a\nb", 0).await.is_err());
    assert!(h.rename("node_none", "x", 0).await.unwrap_err().contains("没有节点"));

    let list = h.set_labels(&id, labels(&["b", " a ", "b"]), 0).await.unwrap();
    assert_eq!(list[1].labels, ["b", "a"]);
    assert!(h.set_labels(&id, labels(&[""]), 0).await.is_err());
    assert!(h.set_labels("node_none", Vec::new(), 0).await.is_err());
    let _ = frames.recv().await.unwrap();

    let list = h.revoke(&id, 0).await.unwrap();
    assert_eq!(list.len(), 1);
    let ServerFrame::NodeChanged { node, removed } = frames.recv().await.unwrap() else {
        panic!("要 node_changed")
    };
    assert_eq!((node.id.as_str(), removed), (id.as_str(), true));
    assert!(h.authenticate(&joined.token).await.unwrap().is_none());
    assert!(h.revoke(&id, 0).await.is_err());
    // 用过的加入码吊销后也不能再换
    assert_eq!(h.claim(&invite.code, None, 2).await.unwrap_err(), JoinError::Invalid);
}

#[test]
fn node_events_are_rate_limited() {
    let mut bucket = session::Bucket::new();
    // 时间由测试给：慢机器上取 5000 次就超过 1 毫秒，按真实时间会多补出一个来。
    let now = std::time::Instant::now();
    // 一下子最多 5000 个，之后按每秒 1000 个补
    assert!((0..5000).all(|_| bucket.take_at(now)));
    assert!(!bucket.take_at(now));
    assert!(bucket.take_at(now + Duration::from_millis(20)));
}

// ---- 起一个总控，用假节点走一遍 ----

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Server {
    _dir: tempfile::TempDir,
    addr: std::net::SocketAddr,
    app: App,
    http: reqwest::Client,
}

async fn start(call_timeout_secs: Option<u64>) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let hub = Hub::new(
        store.clone(),
        &config(Some("https://hub.example.com"), call_timeout_secs),
    );
    hub.load().await.unwrap();
    let runtime = Runtime::new(store, ModelRegistry::new(), RuntimeConfig::default());
    let app = App::new(runtime, ip_core::OrgSpec::default(), None).with_hub(hub);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = crate::router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    // 不走环境里的代理
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    Server {
        _dir: dir,
        addr,
        app,
        http,
    }
}

async fn console(addr: std::net::SocketAddr) -> Ws {
    tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
        .await
        .unwrap()
        .0
}

/// 带请求头连 `/node`。握手被拒时返回 HTTP 状态码。
async fn dial(addr: std::net::SocketAddr, headers: &[(&str, &str)]) -> Result<Ws, u16> {
    let mut req = format!("ws://{addr}/node").into_client_request().unwrap();
    for (k, v) in headers {
        req.headers_mut().insert(
            axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            v.parse().unwrap(),
        );
    }
    match tokio_tungstenite::connect_async(req).await {
        Ok((ws, _)) => Ok(ws),
        Err(tokio_tungstenite::tungstenite::Error::Http(resp)) => Err(resp.status().as_u16()),
        Err(e) => panic!("握手失败：{e}"),
    }
}

/// 假节点：连上、发 `node_hello`、收 `welcome`。
async fn fake_node(
    addr: std::net::SocketAddr,
    token: &str,
    protocol: u32,
    epoch: &str,
    latest_seq: u64,
) -> (Ws, Value) {
    let auth = format!("Bearer {token}");
    let mut ws = dial(addr, &[("authorization", &auth)]).await.unwrap();
    let hello = json!({
        "type": "node_hello", "protocol": protocol, "version": "9.9.9", "epoch": epoch,
        "latest_seq": latest_seq, "hostname": "bj-1", "agents": 3,
    });
    send(&mut ws, &hello).await;
    let welcome = next_json(&mut ws).await;
    assert_eq!(welcome["type"], "welcome", "{welcome}");
    (ws, welcome)
}

async fn send(ws: &mut Ws, v: &Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}

async fn next_json(ws: &mut Ws) -> Value {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("等待超时")
            .expect("连接断了")
            .unwrap();
        if let Message::Text(t) = msg {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

/// 一直收到满足条件的帧，返回它。
async fn until(ws: &mut Ws, done: impl Fn(&Value) -> bool) -> Value {
    loop {
        let v = next_json(ws).await;
        if done(&v) {
            return v;
        }
    }
}

async fn reply(ws: &mut Ws, id: u64) -> Value {
    until(ws, |v| v["type"] == "reply" && v["id"] == id).await
}

/// 发请求并等回复。
async fn request(ws: &mut Ws, id: u64, body: Value) -> Value {
    let mut body = body;
    body["id"] = id.into();
    send(ws, &body).await;
    reply(ws, id).await
}

/// 等关闭帧，返回关闭码。
async fn close_code(ws: &mut Ws) -> u16 {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("等待超时");
        match msg {
            Some(Ok(Message::Close(Some(frame)))) => return frame.code.into(),
            Some(Ok(Message::Close(None))) | None | Some(Err(_)) => return 0,
            Some(Ok(_)) => {}
        }
    }
}

async fn join(s: &Server, code: &str, origin: Option<&str>) -> (u16, Value) {
    let mut req = s
        .http
        .post(format!("http://{}/node/join", s.addr))
        .json(&json!({ "code": code, "hostname": "bj-1" }));
    if let Some(origin) = origin {
        req = req.header("origin", origin);
    }
    let resp = req.send().await.unwrap();
    (resp.status().as_u16(), resp.json().await.unwrap())
}

async fn check(s: &Server, token: &str, origin: Option<&str>) -> (u16, Value) {
    let mut req = s.http.get(format!("http://{}/node/check", s.addr)).bearer_auth(token);
    if let Some(origin) = origin {
        req = req.header("origin", origin);
    }
    let resp = req.send().await.unwrap();
    (resp.status().as_u16(), resp.json().await.unwrap_or(Value::Null))
}

async fn invite_and_join(s: &Server, admin: &mut Ws, id: u64, name: &str) -> (String, String) {
    let invite = request(
        admin,
        id,
        json!({"type": "create_node_invite", "name": name, "labels": ["gpu"]}),
    )
    .await;
    assert_eq!(invite["ok"], true, "{invite}");
    let code = invite["data"]["code"].as_str().unwrap().to_string();
    assert_eq!(
        invite["data"]["command"],
        format!("ip node join https://hub.example.com {code}")
    );
    let (status, joined) = join(s, &code, None).await;
    assert_eq!(status, 200, "{joined}");
    assert_eq!(joined["name"], name);
    assert_eq!(joined["hub_name"], "总控");
    (
        joined["node_id"].as_str().unwrap().to_string(),
        joined["token"].as_str().unwrap().to_string(),
    )
}

fn event(seq: u64, text: &str) -> Value {
    json!({"type": "event", "seq": seq, "event": {"type": "delta", "agent_id": "a", "thread_id": "t", "text": text}})
}

#[tokio::test]
async fn forwards_calls_and_events_through_the_hub() {
    let s = start(None).await;
    let mut admin = console(s.addr).await;
    let hello = next_json(&mut admin).await;
    assert_eq!(hello["type"], "hello");

    // 加入：带 Origin 的不行，同一个码只能换一次
    let invite = request(&mut admin, 1, json!({"type": "create_node_invite", "name": "北京节点"})).await;
    let code = invite["data"]["code"].as_str().unwrap().to_string();
    let (status, body) = join(&s, &code, Some("https://evil.example.com")).await;
    assert_eq!(status, 403, "{body}");
    assert!(body["error"].is_string());
    let (status, joined) = join(&s, &code, None).await;
    assert_eq!(status, 200, "{joined}");
    let (status, body) = join(&s, &code, None).await;
    assert_eq!(status, 400, "{body}");
    let node_id = joined["node_id"].as_str().unwrap().to_string();
    let token = joined["token"].as_str().unwrap().to_string();
    let auth = format!("Bearer {token}");

    // /node/check
    let (status, body) = check(&s, &token, None).await;
    assert_eq!(status, 200);
    assert_eq!(body["node_id"], node_id.as_str());
    assert_eq!(body["hub_name"], "总控");
    assert_eq!(body["protocol"], NODE_PROTOCOL);
    assert_eq!(check(&s, "ipn_wrong", None).await.0, 401);
    assert_eq!(check(&s, &token, Some("https://evil.example.com")).await.0, 403);

    // /node：带 Origin、令牌不对、没令牌都不让连
    assert_eq!(
        dial(
            s.addr,
            &[("authorization", &auth), ("origin", "https://evil.example.com")]
        )
        .await
        .unwrap_err(),
        403
    );
    assert_eq!(
        dial(s.addr, &[("authorization", "Bearer ipn_wrong")])
            .await
            .unwrap_err(),
        401
    );
    assert_eq!(dial(s.addr, &[]).await.unwrap_err(), 401);

    // 节点不在线时立即回错
    let started = std::time::Instant::now();
    let r = request(&mut admin, 2, json!({"type": "list_agents", "node": node_id})).await;
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("不在线"), "{r}");
    assert!(started.elapsed() < Duration::from_secs(2));

    // 假节点连上：控制台看到它上线
    let (mut node, welcome) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    assert_eq!(welcome["node_id"], node_id.as_str());
    assert_eq!(welcome["name"], "北京节点");
    assert_eq!(welcome["hub_name"], "总控");
    assert!(welcome.get("resume_from").is_none());
    let changed = until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "online"
    })
    .await;
    assert_eq!(changed["node"]["id"], node_id.as_str());
    assert_eq!(changed["removed"], false);
    // 第一次连上：控制台要拉一遍这个节点
    let resync = until(&mut admin, |v| v["type"] == "node_resync").await;
    assert_eq!(resync["node"], node_id.as_str());
    // /node/check 不影响正连着的连接
    assert_eq!(check(&s, &token, None).await.0, 200);

    let list = request(&mut admin, 3, json!({"type": "list_nodes"})).await;
    let nodes = list["data"].as_array().unwrap();
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0]["id"], LOCAL_NODE);
    assert_eq!(nodes[0]["is_hub"], true);
    assert_eq!(nodes[0]["state"], "online");
    assert_eq!(nodes[1]["id"], node_id.as_str());
    assert_eq!(nodes[1]["state"], "online");
    assert_eq!(nodes[1]["hostname"], "bj-1");
    assert_eq!(nodes[1]["version"], "9.9.9");
    assert_eq!(nodes[1]["agents"], 3);

    // 转发：控制台的请求带 node，节点收到 call，回的结果原样回给控制台
    send(&mut admin, &json!({"id": 10, "node": node_id, "type": "list_agents"})).await;
    let call = next_json(&mut node).await;
    assert_eq!(call["type"], "call", "{call}");
    assert_eq!(call["caller"], json!({"scope": "admin"}));
    assert_eq!(call["request"], json!({"type": "list_agents"}));
    let call_id = call["call_id"].as_u64().unwrap();
    // 不是在等的 call_id、看不懂的帧，都忽略
    send(
        &mut node,
        &json!({"type": "result", "call_id": call_id + 1000, "ok": true, "data": 1}),
    )
    .await;
    send(&mut node, &json!({"type": "whatever"})).await;
    send(
        &mut node,
        &json!({"type": "result", "call_id": call_id, "ok": true, "data": [{"id": "bj-agent"}]}),
    )
    .await;
    let r = reply(&mut admin, 10).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"], json!([{"id": "bj-agent"}]));
    // 同一个 call_id 不能回两次
    send(
        &mut node,
        &json!({"type": "result", "call_id": call_id, "ok": true, "data": 2}),
    )
    .await;

    // 节点回错
    send(&mut admin, &json!({"id": 11, "node": node_id, "type": "list_tasks"})).await;
    let call = next_json(&mut node).await;
    send(
        &mut node,
        &json!({"type": "result", "call_id": call["call_id"], "ok": false, "error": "节点上坏了"}),
    )
    .await;
    let r = reply(&mut admin, 11).await;
    assert_eq!(
        (r["ok"].clone(), r["error"].clone()),
        (json!(false), json!("节点上坏了"))
    );

    // 只在总控上做的请求带了 node 也不转
    let r = request(&mut admin, 12, json!({"type": "list_nodes", "node": node_id})).await;
    assert_eq!(r["ok"], true);

    // 事件：换成总控的序号、带上 node；重复的序号跳过
    send(&mut node, &event(1, "一")).await;
    send(&mut node, &event(1, "一（重复）")).await;
    send(&mut node, &event(2, "二")).await;
    let mut got = Vec::new();
    while got.len() < 2 {
        let v = until(&mut admin, |v| v["type"] == "event").await;
        assert_eq!(v["node"], node_id.as_str(), "{v}");
        got.push(v);
    }
    let texts: Vec<&str> = got.iter().map(|v| v["event"]["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["一", "二"]);
    assert_eq!(got[1]["seq"].as_u64().unwrap(), got[0]["seq"].as_u64().unwrap() + 1);

    // 节点断开再连上，同一个 epoch：从收到的序号接着补
    node.close(None).await.unwrap();
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "offline"
    })
    .await;
    let (node2, welcome) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 5).await;
    assert_eq!(welcome["resume_from"], 2);
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "online"
    })
    .await;

    // 同一个节点又连上来一个：旧的让位；epoch 不同，控制台要重新拉
    let (mut node3, welcome) = fake_node(s.addr, &token, NODE_PROTOCOL, "e2", 7).await;
    assert!(welcome.get("resume_from").is_none());
    let mut node2 = node2;
    assert_ne!(close_code(&mut node2).await, CLOSE_REVOKED);
    until(&mut admin, |v| {
        v["type"] == "node_resync" && v["node"] == node_id.as_str()
    })
    .await;
    // 新 epoch 下，序号从节点报的 latest_seq 之后算
    send(&mut node3, &event(7, "旧的")).await;
    send(&mut node3, &event(8, "八")).await;
    let v = until(&mut admin, |v| v["type"] == "event").await;
    assert_eq!(v["event"]["text"], "八");
    let list = request(&mut admin, 13, json!({"type": "list_nodes"})).await;
    assert_eq!(list["data"][1]["state"], "online");

    // 吊销：等着的请求回错，节点收到 4401
    send(&mut admin, &json!({"id": 20, "node": node_id, "type": "list_agents"})).await;
    let call = next_json(&mut node3).await;
    assert_eq!(call["type"], "call");
    send(
        &mut admin,
        &json!({"id": 21, "type": "revoke_node", "node_id": node_id}),
    )
    .await;
    // 等着的请求回错、吊销的回复、节点删了的通知，三样到的先后不一定
    let (mut pending, mut revoked, mut removed) = (None, None, None);
    while pending.is_none() || revoked.is_none() || removed.is_none() {
        let v = next_json(&mut admin).await;
        match (v["type"].as_str(), v["id"].as_u64()) {
            (Some("reply"), Some(20)) => pending = Some(v),
            (Some("reply"), Some(21)) => revoked = Some(v),
            (Some("node_changed"), _) if v["removed"] == true => removed = Some(v),
            _ => {}
        }
    }
    let r = pending.unwrap();
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("吊销"), "{r}");
    let r = revoked.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"].as_array().unwrap().len(), 1);
    assert_eq!(removed.unwrap()["node"]["id"], node_id.as_str());
    assert_eq!(close_code(&mut node3).await, CLOSE_REVOKED);
    let r = request(&mut admin, 22, json!({"type": "list_agents", "node": node_id})).await;
    assert!(r["error"].as_str().unwrap().contains("没有节点"), "{r}");
    assert_eq!(check(&s, &token, None).await.0, 401);
    assert_eq!(dial(s.addr, &[("authorization", &auth)]).await.unwrap_err(), 401);
    assert!(s.app.hub.as_ref().unwrap().list(0).await.unwrap().len() == 1);
}

#[tokio::test]
async fn node_status_reaches_consoles_and_the_node_list() {
    let s = start(None).await;
    let mut admin = console(s.addr).await;
    next_json(&mut admin).await;
    let (node_id, token) = invite_and_join(&s, &mut admin, 1, "北京节点").await;
    let (mut node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "online"
    })
    .await;

    // 刚连上、没报过：列表里没有 status
    let list = request(&mut admin, 2, json!({"type": "list_nodes"})).await;
    assert!(list["data"][1].get("status").is_none(), "{list}");

    // 报一次：用的比总共的多的那对去掉，时间换成总控的
    let before = ip_core::now_ms();
    let status = json!({
        "cpu_percent": 37, "cpus": 8,
        "mem_used_bytes": 2048, "mem_total_bytes": 1024,
        "disk_used_bytes": 10, "disk_total_bytes": 100, "at_ms": 1,
    });
    send(&mut node, &json!({"type": "status", "status": status})).await;
    let frame = until(&mut admin, |v| {
        v["type"] == "node_status" && v["node"] == node_id.as_str()
    })
    .await;
    let got = &frame["status"];
    assert_eq!(got["cpu_percent"], 37);
    assert_eq!(got["cpus"], 8);
    assert!(
        got.get("mem_used_bytes").is_none() && got.get("mem_total_bytes").is_none(),
        "{frame}"
    );
    assert_eq!(got["disk_used_bytes"], 10);
    assert!(got["at_ms"].as_i64().unwrap() >= before, "{frame}");

    // 一秒内再报的丢掉
    let again = json!({"cpu_percent": 99, "disk_used_bytes": 10, "disk_total_bytes": 100, "at_ms": 1});
    send(&mut node, &json!({"type": "status", "status": again})).await;
    // 格式不对的忽略，连接照常
    send(&mut node, &json!({"type": "status", "status": "很忙"})).await;
    let list = request(&mut admin, 3, json!({"type": "list_nodes"})).await;
    assert_eq!(list["data"][1]["id"], node_id.as_str());
    assert_eq!(list["data"][1]["status"]["cpu_percent"], 37, "{list}");

    // 总控自己取样：推 node_status（node 是 local），列表里 local 带上
    s.app
        .hub
        .as_ref()
        .unwrap()
        .set_local_status(crate::host_status::HostStatus {
            at_ms: 5,
            cpu_percent: Some(12),
            ..Default::default()
        });
    until(&mut admin, |v| v["type"] == "node_status" && v["node"] == "local").await;
    let list = request(&mut admin, 4, json!({"type": "list_nodes"})).await;
    assert_eq!(list["data"][0]["status"]["cpu_percent"], 12, "{list}");

    // 下线后列表里不再带状态
    drop(node);
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "offline"
    })
    .await;
    let list = request(&mut admin, 5, json!({"type": "list_nodes"})).await;
    assert!(list["data"][1].get("status").is_none(), "{list}");
}

/// 等总控的通知广播里下一条满足条件的。
async fn next_outgoing(
    rx: &mut tokio::sync::broadcast::Receiver<std::sync::Arc<crate::notify::Outgoing>>,
    done: impl Fn(&crate::notify::Outgoing) -> bool,
) -> crate::notify::Outgoing {
    loop {
        let out = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等通知超时")
            .unwrap();
        if done(&out) {
            return (*out).clone();
        }
    }
}

#[tokio::test]
async fn node_alerts_are_relayed_with_the_node_name() {
    use crate::notify::Outgoing;
    let s = start(None).await;
    let mut admin = console(s.addr).await;
    next_json(&mut admin).await;
    let (node_id, token) = invite_and_join(&s, &mut admin, 1, "北京节点").await;
    let (mut node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "online"
    })
    .await;
    let mut rx = s.app.notifier.subscribe();

    let alert = json!({
        "kind": "approval", "level": "needs_me", "title": "小宏 要你审批", "body": "x".repeat(1000),
        "tag": "approval:a1", "thread_id": "t1", "role_id": "macro", "at_ms": 1,
    });
    send(&mut node, &json!({"type": "alert", "alert": alert})).await;
    let Outgoing::Alert(a) = next_outgoing(&mut rx, |o| matches!(o, Outgoing::Alert(_))).await else {
        unreachable!()
    };
    assert_eq!(a.title, "【北京节点】小宏 要你审批");
    assert_eq!(a.tag, format!("node:{node_id}:approval:a1"));
    assert_eq!(a.node.as_deref(), Some(node_id.as_str()));
    assert_eq!(a.body.chars().count(), 400);
    assert!(a.at_ms > 1);
    // 控制台照设备的通知设置收到（默认只收要人处理的）
    let frame = until(&mut admin, |v| v["type"] == "alert").await;
    assert_eq!(frame["alert"]["node"], node_id.as_str(), "{frame}");

    send(&mut node, &json!({"type": "dismiss", "tag": "approval:a1"})).await;
    let d = next_outgoing(&mut rx, |o| matches!(o, Outgoing::Dismiss(_))).await;
    assert_eq!(d, Outgoing::Dismiss(format!("node:{node_id}:approval:a1")));

    // 格式不对的忽略；太多的丢掉，连接照常
    send(&mut node, &json!({"type": "alert", "alert": "很急"})).await;
    for i in 0..60 {
        send(&mut node, &json!({"type": "dismiss", "tag": format!("t{i}")})).await;
    }
    let r = request(&mut admin, 2, json!({"type": "list_nodes"})).await;
    assert_eq!(r["data"][1]["state"], "online", "{r}");
    let mut got = 0;
    while let Ok(Ok(_)) = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await {
        got += 1;
    }
    // 一下子最多 30 条，前面已经用掉两条（一条通知、一条撤销），之后每秒补一条。
    assert!((28..=31).contains(&got), "限速后收到 {got} 条");
}

#[tokio::test]
async fn offline_nodes_raise_an_alert_that_is_withdrawn_when_they_return() {
    use crate::notify::{AlertKind, Outgoing};
    let s = start(None).await;
    let hub = s.app.hub.clone().unwrap();
    let mut admin = console(s.addr).await;
    next_json(&mut admin).await;
    let (node_id, token) = invite_and_join(&s, &mut admin, 1, "北京节点").await;
    let mut rx = s.app.notifier.subscribe();

    // 断开马上连回来：不发。等得久一点，慢机器上重连一次可能要几百毫秒。
    hub.set_offline_alert_after(Duration::from_secs(2));
    let (node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    drop(node);
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "offline"
    })
    .await;
    let (node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert!(rx.try_recv().is_err(), "很快连回来的不该发离线通知");

    // 断开不回来：发一条，要人处理
    hub.set_offline_alert_after(Duration::from_millis(300));
    drop(node);
    let Outgoing::Alert(a) = next_outgoing(&mut rx, |o| matches!(o, Outgoing::Alert(_))).await else {
        unreachable!()
    };
    assert_eq!(a.kind, AlertKind::NodeOffline);
    assert_eq!(a.title, "节点「北京节点」离线了");
    assert_eq!(a.tag, format!("node:{node_id}:offline"));

    // 连回来：撤掉
    let (_node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    let d = next_outgoing(&mut rx, |o| matches!(o, Outgoing::Dismiss(_))).await;
    assert_eq!(d, Outgoing::Dismiss(format!("node:{node_id}:offline")));
}

#[tokio::test]
async fn offline_timer_restarts_after_a_brief_reconnection() {
    let s = start(None).await;
    let hub = s.app.hub.clone().unwrap();
    let mut admin = console(s.addr).await;
    next_json(&mut admin).await;
    let (_, token) = invite_and_join(&s, &mut admin, 1, "节点 A").await;
    let mut rx = s.app.notifier.subscribe();

    hub.set_offline_alert_after(Duration::from_secs(2));
    let (node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    drop(node);
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "offline"
    })
    .await;

    // 第二次断开有自己的期限。等过第一次的期限也不应提前收到提醒。
    let (node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    hub.set_offline_alert_after(Duration::from_secs(60));
    drop(node);
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "offline"
    })
    .await;
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert!(rx.try_recv().is_err(), "上次断开的计时器不能替本次断开发通知");
}

#[tokio::test]
async fn offline_alert_is_dismissed_on_revoke() {
    use crate::notify::{AlertKind, Outgoing};
    let s = start(None).await;
    let hub = s.app.hub.clone().unwrap();
    let mut admin = console(s.addr).await;
    next_json(&mut admin).await;
    let (id, token) = invite_and_join(&s, &mut admin, 1, "节点 A").await;
    let mut rx = s.app.notifier.subscribe();
    hub.set_offline_alert_after(Duration::from_millis(100));
    let (node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    drop(node);
    let Outgoing::Alert(alert) = next_outgoing(&mut rx, |o| matches!(o, Outgoing::Alert(_))).await else {
        unreachable!()
    };
    assert_eq!(alert.kind, AlertKind::NodeOffline);
    hub.revoke(&id, 0).await.unwrap();
    assert_eq!(
        *rx.try_recv().expect("吊销后应立即撤销离线提醒"),
        Outgoing::Dismiss(alert.tag)
    );
}

#[tokio::test]
async fn fanout_asks_the_hub_and_every_node() {
    let s = start(None).await;
    let mut admin = console(s.addr).await;
    next_json(&mut admin).await;
    let (online, token) = invite_and_join(&s, &mut admin, 1, "北京节点").await;
    let (offline, _) = invite_and_join(&s, &mut admin, 2, "上海节点").await;
    let (mut node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "online"
    })
    .await;

    send(&mut admin, &json!({"id": 3, "type": "list_agents", "node": "*"})).await;
    let call = until(&mut node, |v| v["type"] == "call").await;
    assert_eq!(call["request"]["type"], "list_agents");
    send(
        &mut node,
        &json!({"type": "result", "call_id": call["call_id"], "ok": true, "data": [{"id": "macro-1"}]}),
    )
    .await;
    let r = reply(&mut admin, 3).await;
    assert_eq!(r["ok"], true, "{r}");
    let replies = r["data"].as_array().unwrap();
    assert_eq!(replies.len(), 3, "{r}");
    assert_eq!(replies[0]["node"], "local");
    assert_eq!(replies[0]["ok"], true);
    assert!(replies[0]["data"].is_array());
    assert_eq!(replies[1]["node"], online.as_str());
    assert_eq!(replies[1]["data"][0]["id"], "macro-1");
    assert_eq!(replies[2]["node"], offline.as_str());
    assert_eq!(replies[2]["ok"], false);
    assert!(replies[2]["error"].as_str().unwrap().contains("不在线"), "{r}");

    // 不是只读列表的请求不能发给 *
    let r = request(&mut admin, 4, json!({"type": "send", "text": "hi", "node": "*"})).await;
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("只读"), "{r}");
}

#[tokio::test]
async fn incompatible_nodes_are_closed_but_stay_listed() {
    let s = start(None).await;
    let mut admin = console(s.addr).await;
    let (node_id, token) = invite_and_join(&s, &mut admin, 1, "老节点").await;
    let auth = format!("Bearer {token}");

    // 先连一个对得上的，再来一个协议不同的：旧连接让位，新连接用 4426 关掉
    let (mut good, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    let mut ws = dial(s.addr, &[("authorization", &auth)]).await.unwrap();
    let hello = json!({
        "type": "node_hello", "protocol": NODE_PROTOCOL + 1, "version": "99.0.0", "epoch": "e9",
        "latest_seq": 0, "agents": 1,
    });
    send(&mut ws, &hello).await;
    let frame = loop {
        match tokio::time::timeout(Duration::from_secs(10), ws.next()).await.unwrap() {
            Some(Ok(Message::Close(Some(frame)))) => break frame,
            Some(Ok(_)) => {}
            other => panic!("要关闭帧：{other:?}"),
        }
    };
    assert_eq!(u16::from(frame.code), crate::node_wire::CLOSE_INCOMPATIBLE);
    assert!(frame.reason.contains("升级总控"), "{}", frame.reason);
    assert_ne!(close_code(&mut good).await, 0);

    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "incompatible"
    })
    .await;
    let r = request(&mut admin, 2, json!({"type": "list_agents", "node": node_id})).await;
    assert!(r["error"].as_str().unwrap().contains("不兼容"), "{r}");
    let r = request(&mut admin, 3, json!({"type": "list_nodes"})).await;
    assert_eq!(r["data"][1]["state"], "incompatible");
    assert_eq!(r["data"][1]["version"], "99.0.0");
    assert_eq!(r["data"][1]["labels"], json!(["gpu"]));

    // 升级后协议对得上了：又是在线
    let (_good, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e2", 0).await;
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "online"
    })
    .await;
}

#[tokio::test]
async fn calls_time_out_and_disconnects_fail_pending_calls() {
    let s = start(Some(1)).await;
    let mut admin = console(s.addr).await;
    let (node_id, token) = invite_and_join(&s, &mut admin, 1, "慢节点").await;
    let (mut node, _) = fake_node(s.addr, &token, NODE_PROTOCOL, "e1", 0).await;
    let hub = s.app.hub.clone().unwrap();
    let caller = HubCaller {
        name: Some("张三的手机".into()),
        scope: Scope::Daily,
    };

    let started = std::time::Instant::now();
    let err = hub
        .call(&node_id, caller.clone(), Request::ListAgents)
        .await
        .unwrap_err();
    assert_eq!(err, "节点 慢节点 1 秒没回");
    assert!(started.elapsed() < Duration::from_secs(3));
    let call = next_json(&mut node).await;
    assert_eq!(call["caller"], json!({"name": "张三的手机", "scope": "daily"}));
    // 超时以后回的不算
    send(
        &mut node,
        &json!({"type": "result", "call_id": call["call_id"], "ok": true}),
    )
    .await;

    // 改名后错误里用新名字；节点断开时等着的请求立即回错
    let r = request(
        &mut admin,
        2,
        json!({"type": "rename_node", "node_id": node_id, "name": "新名字"}),
    )
    .await;
    assert_eq!(r["data"][1]["name"], "新名字");
    let pending = {
        let hub = hub.clone();
        let node_id = node_id.clone();
        tokio::spawn(async move { hub.call(&node_id, caller, Request::ListAgents).await })
    };
    let _ = next_json(&mut node).await;
    drop(node);
    let err = tokio::time::timeout(Duration::from_secs(5), pending)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(err.contains("断开") || err.contains("秒没回"), "{err}");
    until(&mut admin, |v| {
        v["type"] == "node_changed" && v["node"]["state"] == "offline"
    })
    .await;
    let r = request(
        &mut admin,
        3,
        json!({"type": "set_node_labels", "node_id": node_id, "labels": ["a", "a", " b "]}),
    )
    .await;
    assert_eq!(r["data"][1]["labels"], json!(["a", "b"]));
    assert_eq!(r["data"][1]["state"], "offline");
}

#[tokio::test]
async fn nodes_must_say_hello_first() {
    let s = start(None).await;
    let mut admin = console(s.addr).await;
    let (_, token) = invite_and_join(&s, &mut admin, 1, "节点").await;
    let auth = format!("Bearer {token}");
    let mut ws = dial(s.addr, &[("authorization", &auth)]).await.unwrap();
    send(&mut ws, &event(1, "先发事件")).await;
    assert_eq!(close_code(&mut ws).await, 1008);
}
