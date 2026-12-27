use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use ip_core::{Agent, ModelSlot, OrgSpec, Role};
use ip_models::{ModelRegistry, Price, ScriptedModel, ScriptedTurn, Usage};
use ip_runtime::{AgentSetup, Runtime, RuntimeConfig};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

use crate::{App, Config, router};

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub(crate) struct Server {
    _dir: tempfile::TempDir,
    pub(crate) addr: std::net::SocketAddr,
    pub(crate) app: App,
}

pub(crate) async fn start(token: Option<&str>) -> Server {
    start_with(token, None).await
}

async fn start_with(token: Option<&str>, rules: Option<&str>) -> Server {
    start_scripted(token, rules, vec![ScriptedTurn::Text("CPI 同比上涨 0.3%".into())]).await
}

async fn start_scripted(token: Option<&str>, rules: Option<&str>, turns: Vec<ScriptedTurn>) -> Server {
    start_with_schedules(token, rules, None, turns).await
}

async fn start_with_schedules(
    token: Option<&str>,
    rules: Option<&str>,
    schedules: Option<&str>,
    turns: Vec<ScriptedTurn>,
) -> Server {
    let usage = Usage {
        prompt_tokens: 1000,
        completion_tokens: 0,
        cached_tokens: 0,
        cache_write_tokens: 0,
    };
    start_with_model(
        token,
        rules,
        schedules,
        Arc::new(ScriptedModel::new(turns).with_usage(usage)),
    )
    .await
}

async fn start_with_model(
    token: Option<&str>,
    rules: Option<&str>,
    schedules: Option<&str>,
    model: Arc<dyn ip_models::ModelClient>,
) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let mut models = ModelRegistry::new();
    models.insert("fake", model);
    // 只给语义分派用的模型标价：每次调用 1000 输入 token，$0.001。
    models.set_price(
        "fake/judge",
        Price {
            input: 1.0,
            cached_input: None,
            output: 1.0,
            cache_write: None,
        },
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
    let agent = Agent {
        id: "macro-1".into(),
        role: "macro".into(),
        name: "小宏".into(),
        celestial_style: None,
        ..Default::default()
    };
    runtime
        .spawn_agent(AgentSetup {
            agent,
            role: role.clone(),
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    let org = OrgSpec { roles: vec![role] };
    // 小宏的工作目录里放一份报告，测 list_reports、read_report。
    let ws = dir.path().join("ws-macro-1");
    std::fs::create_dir_all(ws.join("reports")).unwrap();
    std::fs::write(ws.join("reports").join("2026-11-16-cpi.md"), "# CPI\n\n同比 2.9%").unwrap();
    let mut app = App::new(runtime, org.clone(), token.map(String::from))
        .with_workspaces(std::collections::HashMap::from([("macro-1".into(), ws)]));
    if let Some(spec) = rules {
        let agents = app.runtime().agents();
        app = app.with_router(ip_router::Router::new(serde_saphyr::from_str(spec).unwrap(), &org, &agents).unwrap());
    }
    if let Some(yaml) = schedules {
        let specs = serde_saphyr::from_str(yaml).unwrap();
        let agents = vec![("macro-1".to_string(), "macro".to_string())];
        app = app.with_schedules(crate::schedule::Schedules::new(specs, &org, &agents).unwrap());
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    Server { _dir: dir, addr, app }
}

async fn connect(addr: std::net::SocketAddr, query: &str) -> Result<Ws, tokio_tungstenite::tungstenite::Error> {
    tokio_tungstenite::connect_async(format!("ws://{addr}/ws{query}"))
        .await
        .map(|(ws, _)| ws)
}

/// 带自定义请求头握手，模拟浏览器发来的 `Origin`、被改写的 `Host`。返回 HTTP 状态码或连接。
async fn connect_headers(addr: std::net::SocketAddr, query: &str, headers: &[(&str, &str)]) -> Result<Ws, u16> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut req = format!("ws://{addr}/ws{query}").into_client_request().unwrap();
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

async fn next_json(ws: &mut Ws) -> Value {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("等待超时")
            .unwrap()
            .unwrap();
        if let Message::Text(t) = msg {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

/// 发请求并等对应 id 的回复，途中的事件收集起来返回。
async fn request(ws: &mut Ws, id: u64, body: Value) -> (Value, Vec<Value>) {
    let mut body = body;
    body["id"] = id.into();
    ws.send(Message::Text(body.to_string().into())).await.unwrap();
    let mut events = Vec::new();
    loop {
        let v = next_json(ws).await;
        if v["type"] == "reply" && v["id"] == id {
            return (v, events);
        }
        events.push(v);
    }
}

#[tokio::test]
async fn chat_roundtrip_over_websocket() {
    let s = start(None).await;
    let mut ws = connect(s.addr, "").await.unwrap();

    let (roles, _) = request(&mut ws, 1, json!({"type": "list_roles"})).await;
    assert_eq!(roles["data"][0]["id"], "macro");
    let (agents, _) = request(&mut ws, 2, json!({"type": "list_agents"})).await;
    assert_eq!(agents["data"][0]["name"], "小宏");

    let (sent, mut events) = request(
        &mut ws,
        3,
        json!({"type": "send", "agent_id": "macro-1", "text": "点评一下本月 CPI", "author": "张三"}),
    )
    .await;
    assert_eq!(sent["ok"], true, "{sent}");
    assert_eq!(sent["data"]["agent_id"], "macro-1");
    assert!(sent["data"]["decision"].is_null());
    let thread = sent["data"]["message"]["thread_id"].as_str().unwrap().to_string();
    while !events.iter().any(|e| e["event"]["type"] == "turn_finished") {
        events.push(next_json(&mut ws).await);
    }
    let streamed: String = events
        .iter()
        .filter(|e| e["event"]["type"] == "delta")
        .map(|e| e["event"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(streamed, "CPI 同比上涨 0.3%");

    let (history, _) = request(&mut ws, 4, json!({"type": "history", "thread_id": thread})).await;
    let history = history["data"].as_array().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0]["author"], json!({"kind": "human", "name": "张三"}));

    let (threads, _) = request(&mut ws, 5, json!({"type": "list_threads"})).await;
    assert_eq!(threads["data"][0]["thread_id"], thread.as_str());
    assert_eq!(threads["data"][0]["message_count"], 2);

    let (hits, _) = request(&mut ws, 6, json!({"type": "search", "query": "同比上涨"})).await;
    assert_eq!(hits["data"].as_array().unwrap().len(), 1, "{hits}");
}

/// 收事件直到一轮结束，返回途中所有事件帧。
async fn until_turn_finished(ws: &mut Ws, mut frames: Vec<Value>) -> Vec<Value> {
    while !frames.iter().any(|e| e["event"]["type"] == "turn_finished") {
        frames.push(next_json(ws).await);
    }
    frames
}

/// 断线重连补发（`docs/ip/m2-spec.md` D-29）。
#[tokio::test]
async fn resumes_events_after_reconnect() {
    let s = start(None).await;
    let mut ws = connect(s.addr, "").await.unwrap();
    let hello = next_json(&mut ws).await;
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["protocol"], crate::events::PROTOCOL_VERSION);
    assert_eq!(hello["resumed"], false);
    assert_eq!(hello["seq"], 0);
    let epoch = hello["epoch"].as_str().unwrap().to_string();

    let (_, events) = request(
        &mut ws,
        1,
        json!({"type": "send", "agent_id": "macro-1", "text": "第一轮"}),
    )
    .await;
    let mut events = until_turn_finished(&mut ws, events).await;
    // 小宏的工作目录里有一份报告：这一轮结束后主机第一次看到，跟着推一条 `reports_changed`（D-52）。
    while !events.iter().any(|e| e["event"]["type"] == "reports_changed") {
        events.push(next_json(&mut ws).await);
    }
    let seqs: Vec<u64> = events.iter().map(|e| e["seq"].as_u64().unwrap()).collect();
    assert_eq!(seqs, (1..=seqs.len() as u64).collect::<Vec<_>>(), "序号从 1 起、连续");
    let seen = *seqs.last().unwrap();
    drop(ws);

    // 断开期间另一个连接发了一轮
    let mut other = connect(s.addr, "").await.unwrap();
    assert_eq!(next_json(&mut other).await["seq"], seen);
    let (_, events) = request(
        &mut other,
        1,
        json!({"type": "send", "agent_id": "macro-1", "text": "第二轮"}),
    )
    .await;
    let missed: Vec<Value> = until_turn_finished(&mut other, events).await;
    let latest = missed.last().unwrap()["seq"].as_u64().unwrap();

    // 带上次的序号重连：先 hello，再按顺序补发断开期间的事件
    let mut back = connect(s.addr, &format!("?since={seen}&epoch={epoch}")).await.unwrap();
    let hello = next_json(&mut back).await;
    assert_eq!(
        (hello["resumed"].clone(), hello["seq"].clone()),
        (json!(true), json!(seen))
    );
    let mut replayed = Vec::new();
    for _ in seen..latest {
        replayed.push(next_json(&mut back).await);
    }
    assert_eq!(replayed, missed);
    // 补完之后接着收请求的回复，没有多余的帧
    let (r, extra) = request(&mut back, 2, json!({"type": "list_roles"})).await;
    assert_eq!(r["ok"], true);
    assert!(extra.is_empty(), "{extra:?}");

    // epoch 不对（服务重启过）或序号比服务端还新：不补发，客户端重新拉
    for query in [
        format!("?since={seen}&epoch=old"),
        format!("?since={}&epoch={epoch}", latest + 5),
    ] {
        let mut ws = connect(s.addr, &query).await.unwrap();
        let hello = next_json(&mut ws).await;
        assert_eq!(hello["resumed"], false, "{query}");
        assert_eq!(hello["seq"], latest);
        let (_, extra) = request(&mut ws, 1, json!({"type": "list_roles"})).await;
        assert!(extra.is_empty(), "{query}: {extra:?}");
    }
}

/// 连接跟不上广播时，从留着的事件里补上；留着的也补不上才发 `lagged`。
#[tokio::test]
async fn slow_connections_catch_up_from_kept_events() {
    let s = start(None).await;
    // 广播通道只积压 1 帧，事件一多这个连接必然跟不上。
    let mut app = s.app.clone();
    app.events = Arc::new(crate::events::EventLog::new(4096, usize::MAX, 1));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    let delta = |n: u32| ip_runtime::RuntimeEvent::Delta {
        agent_id: "macro-1".into(),
        thread_id: "t".into(),
        text: n.to_string(),
    };

    let mut ws = connect(addr, "").await.unwrap();
    assert_eq!(next_json(&mut ws).await["type"], "hello");
    // 测试跑在单线程运行时上，这个循环里连接的任务插不进来，广播通道一定会溢出。
    for n in 1..=2000 {
        app.events.push(delta(n));
    }
    for seq in 1..=2000u64 {
        let frame = next_json(&mut ws).await;
        assert_eq!(
            (frame["type"].clone(), frame["seq"].clone()),
            (json!("event"), json!(seq))
        );
    }

    // 一下子来 5000 个，超过留着的 4096 个：补不上，发一次 lagged，然后接着推新的。
    for n in 1..=5000 {
        app.events.push(delta(n));
    }
    let lagged = next_json(&mut ws).await;
    assert_eq!(lagged, json!({"type": "lagged", "skipped": 7000 - 4096 - 2000}));
    app.events.push(delta(0));
    assert_eq!(next_json(&mut ws).await["seq"], 7001);
}

#[tokio::test]
async fn bad_requests_get_error_replies() {
    let s = start(None).await;
    let mut ws = connect(s.addr, "").await.unwrap();
    let (r, _) = request(&mut ws, 1, json!({"type": "send", "agent_id": "nobody", "text": "hi"})).await;
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("nobody"));
    let (r, _) = request(&mut ws, 2, json!({"type": "no_such_request"})).await;
    assert_eq!(r["ok"], false);
    let (r, _) = request(&mut ws, 3, json!({"type": "send", "agent_id": "macro-1", "text": "  "})).await;
    assert_eq!(r["ok"], false);
}

#[tokio::test]
async fn token_is_required_when_configured() {
    let s = start(Some("s3cret")).await;
    assert!(connect(s.addr, "").await.is_err());
    assert!(connect(s.addr, "?token=wrong").await.is_err());
    let mut ws = connect(s.addr, "?token=s3cret").await.unwrap();
    let (r, _) = request(&mut ws, 1, json!({"type": "list_agents"})).await;
    assert_eq!(r["ok"], true);
}

/// 设备配对（backlog F-7）：共用令牌生成配对码，设备换到自己的令牌，署名用设备名，吊销后立即断开。
#[tokio::test]
async fn devices_pair_sign_with_their_name_and_can_be_revoked() {
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (me, _) = request(&mut admin, 1, json!({"type": "who_am_i"})).await;
    assert_eq!(me["data"], json!({"device": null, "scope": "admin"}));
    let (p, _) = request(
        &mut admin,
        2,
        json!({"type": "create_pairing", "name": "张三的手机", "link_base": "https://ip.example.com"}),
    )
    .await;
    let code = p["data"]["code"].as_str().unwrap().to_string();
    assert_eq!(p["data"]["link"], format!("https://ip.example.com/#/pair/{code}"));

    let http = reqwest::Client::new();
    let pair = |body: Value, origin: Option<&'static str>| {
        let mut req = http.post(format!("http://{}/pair", s.addr)).json(&body);
        if let Some(o) = origin {
            req = req.header("Origin", o);
        }
        req.send()
    };
    // 别的网页借浏览器来换令牌：挡在来源检查
    assert_eq!(
        pair(json!({"code": code}), Some("https://evil.example"))
            .await
            .unwrap()
            .status(),
        403
    );
    let wrong = if code == "000000" { "000001" } else { "000000" };
    assert_eq!(pair(json!({"code": wrong}), None).await.unwrap().status(), 400);
    let claimed: Value = pair(json!({"code": code}), None).await.unwrap().json().await.unwrap();
    let token = claimed["token"].as_str().unwrap().to_string();
    let device_id = claimed["device"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        pair(json!({"code": code}), None).await.unwrap().status(),
        400,
        "配对码只能用一次"
    );

    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();
    let (me, _) = request(&mut phone, 1, json!({"type": "who_am_i"})).await;
    assert_eq!(me["data"]["device"]["name"], "张三的手机");
    assert_eq!(me["data"]["scope"], "daily", "新配对的设备是“日常”权限");
    let (r, _) = request(&mut phone, 2, json!({"type": "list_devices"})).await;
    assert_eq!(r["ok"], false, "日常设备不能管理设备");
    // 自填的署名不算数
    let (sent, _) = request(
        &mut phone,
        3,
        json!({"type": "send", "agent_id": "macro-1", "text": "看看 CPI", "author": "冒充的名字"}),
    )
    .await;
    assert_eq!(
        sent["data"]["message"]["author"],
        json!({"kind": "human", "name": "张三的手机"})
    );

    let (list, _) = request(&mut admin, 3, json!({"type": "list_devices"})).await;
    assert_eq!(list["data"][0]["online"], true);
    let (list, _) = request(
        &mut admin,
        4,
        json!({"type": "rename_device", "device_id": device_id, "name": "张三的新手机"}),
    )
    .await;
    assert_eq!(list["data"][0]["name"], "张三的新手机");
    // 连着的时候改名，之后的署名就用新名字
    let (sent, _) = request(
        &mut phone,
        4,
        json!({"type": "send", "agent_id": "macro-1", "text": "再看看 PPI"}),
    )
    .await;
    assert_eq!(sent["data"]["message"]["author"]["name"], "张三的新手机");
    let (list, _) = request(&mut admin, 5, json!({"type": "revoke_device", "device_id": device_id})).await;
    assert_eq!(list["data"], json!([]));
    // 吊销后连接立即断开，令牌也不能再用
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(msg)) = phone.next().await {
            if matches!(msg, Message::Close(_)) {
                return true;
            }
        }
        true
    })
    .await
    .unwrap();
    assert!(closed);
    assert!(connect(s.addr, &format!("?token={token}")).await.is_err());
}

/// 管理端生成配对码，换到一台设备的令牌和 id。
async fn pair_device(s: &Server, admin: &mut Ws, name: &str) -> (String, String) {
    let (p, _) = request(admin, 900, json!({"type": "create_pairing", "name": name})).await;
    let code = p["data"]["code"].as_str().unwrap();
    let claimed: Value = reqwest::Client::new()
        .post(format!("http://{}/pair", s.addr))
        .json(&json!({"code": code}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    (
        claimed["token"].as_str().unwrap().to_string(),
        claimed["device"]["id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn pause_and_resume_over_ws() {
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (token, _) = pair_device(&s, &mut admin, "李四的手机").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();

    let (r, _) = request(&mut phone, 1, json!({"type": "pause_agent", "agent_id": "macro-1"})).await;
    assert_eq!(r["ok"], true, "{r}");
    let paused = &r["data"][0];
    assert_eq!(paused["agent_id"], "macro-1");
    // 暂停人记成配对设备的名字，客户端自己写的不算。
    assert_eq!(paused["paused_by"], "李四的手机", "{r}");
    let (r, _) = request(&mut phone, 2, json!({"type": "list_paused_agents"})).await;
    assert_eq!(r["data"].as_array().unwrap().len(), 1, "{r}");
    let (r, _) = request(&mut phone, 3, json!({"type": "resume_agent", "agent_id": "macro-1"})).await;
    assert!(r["data"][0].get("paused_by").is_none(), "{r}");
    let (r, _) = request(&mut phone, 4, json!({"type": "list_paused_agents"})).await;
    assert_eq!(r["data"], json!([]), "{r}");
    let (r, _) = request(&mut phone, 5, json!({"type": "pause_agent", "agent_id": "ghost"})).await;
    assert_eq!(r["ok"], false, "{r}");
}

#[tokio::test]
async fn daily_devices_only_get_daily_requests() {
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (token, id) = pair_device(&s, &mut admin, "李四的手机").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();

    // 日常：对话、任务、审批、报告，以及两样只读的（路由规则、关了记忆的对话）
    for (n, body) in [
        json!({"type": "list_threads"}),
        json!({"type": "list_tasks"}),
        json!({"type": "list_approvals"}),
        json!({"type": "list_reports"}),
        json!({"type": "list_rules"}),
        json!({"type": "list_memory_off_threads"}),
        json!({"type": "spend_today"}),
        json!({"type": "list_progress"}),
        // 只读的定时任务表：顶部「小组进程」卷帘的今日日程（D-48）
        json!({"type": "list_schedules"}),
        // 叫停员工手上的工作（D-49），手上没活时什么都不做
        json!({"type": "stop_agent", "agent_id": "macro-1"}),
        // 暂停、恢复、连带叫停（D-57）
        json!({"type": "stop_agent", "agent_id": "macro-1", "cascade": true}),
        json!({"type": "pause_agent", "agent_id": "macro-1", "cascade": true}),
        json!({"type": "list_paused_agents"}),
        json!({"type": "resume_agent", "agent_id": "macro-1", "cascade": true}),
    ]
    .into_iter()
    .enumerate()
    {
        let (r, _) = request(&mut phone, n as u64 + 1, body.clone()).await;
        assert_eq!(r["ok"], true, "{body}");
    }
    // 管理：改路由、规则草案、定时任务、记忆、设备
    for (n, body) in [
        json!({"type": "list_rule_drafts"}),
        json!({"type": "run_schedule", "schedule_id": "x"}),
        json!({"type": "get_memory", "role_id": "macro"}),
        json!({"type": "clear_memory", "role_id": "macro"}),
        json!({"type": "set_thread_memory", "thread_id": "t", "enabled": false}),
        json!({"type": "list_devices"}),
        json!({"type": "set_device_scope", "device_id": id, "scope": "admin"}),
        // 在线改组织（D-42）
        json!({"type": "create_role", "role": {"id": "r", "description": "x", "model": {"default": "fake/m"}}}),
        json!({"type": "create_agent", "agent_id": "x", "role": "macro", "name": "x"}),
        json!({"type": "update_agent", "agent_id": "macro-1", "celestial_style": "mars"}),
        json!({"type": "delete_agent", "agent_id": "macro-1"}),
        // 团队上下文审核页的登录码（docs/ip/desktop.md 8.3）
        json!({"type": "open_context_review"}),
        // 在线改定时任务（D-46）
        json!({"type": "save_schedule", "schedule": {"id": "x", "cron": "0 9 * * *", "text": "x"}}),
        json!({"type": "set_schedule_enabled", "schedule_id": "x", "enabled": false}),
        json!({"type": "delete_schedule", "schedule_id": "x"}),
        // 只读的模型槽列表（D-53）只给管理设备的表单用
        json!({"type": "list_model_slots"}),
    ]
    .into_iter()
    .enumerate()
    {
        let (r, _) = request(&mut phone, n as u64 + 100, body.clone()).await;
        assert_eq!(r["ok"], false, "{body}");
        assert!(r["error"].as_str().unwrap().contains("日常"), "{body}: {r}");
    }

    // 给了“管理”，连着的连接下一个请求就能用；收回后又不能用
    let (list, _) = request(
        &mut admin,
        1,
        json!({"type": "set_device_scope", "device_id": id, "scope": "admin"}),
    )
    .await;
    assert_eq!(list["data"][0]["scope"], "admin");
    let (me, _) = request(&mut phone, 200, json!({"type": "who_am_i"})).await;
    assert_eq!(me["data"]["scope"], "admin");
    let (r, _) = request(&mut phone, 201, json!({"type": "list_rule_drafts"})).await;
    assert_eq!(r["ok"], true);
    let (r, _) = request(
        &mut phone,
        202,
        json!({"type": "set_device_scope", "device_id": id, "scope": "daily"}),
    )
    .await;
    assert_eq!(r["data"][0]["scope"], "daily", "管理设备也能管理设备，包括自己");
    let (r, _) = request(&mut phone, 203, json!({"type": "list_rule_drafts"})).await;
    assert_eq!(r["ok"], false);
}

/// 一直读到满足条件的那一帧（含），返回读到的所有帧。
async fn frames_until(ws: &mut Ws, mut frames: Vec<Value>, done: impl Fn(&Value) -> bool) -> Vec<Value> {
    while !frames.iter().any(&done) {
        frames.push(next_json(ws).await);
    }
    frames
}

fn alerts(frames: &[Value]) -> Vec<&Value> {
    frames
        .iter()
        .filter(|f| f["type"] == "alert")
        .map(|f| &f["alert"])
        .collect()
}

/// 通知规则（`docs/ip/m2-spec.md` D-32）：每个连接按自己的设置收通知。
#[tokio::test]
async fn alerts_follow_each_connections_settings() {
    let rules = "rules: [{ id: 数据点评, when: { any: [CPI, PPI] }, to: { role: macro } }]";
    let s = start_with(None, Some(rules)).await;
    let mut admin = connect(s.addr, "").await.unwrap();
    let (token, _) = pair_device(&s, &mut admin, "手机").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();
    // 日常设备能改自己的通知设置：全部都要
    let (saved, _) = request(
        &mut phone,
        1,
        json!({"type": "set_notify_settings", "settings": {"level": "all", "muted_roles": [], "mute_until_ms": null, "preview": true}}),
    )
    .await;
    assert_eq!(saved["data"]["level"], "all", "{saved}");
    let (mine, _) = request(&mut admin, 1, json!({"type": "get_notify_settings"})).await;
    assert_eq!(
        mine["data"]["level"], "needs_me",
        "共用令牌的设置是另一份，默认只推需要我的"
    );

    // 员工回复了（“全部”一档），然后来了一张审批卡（“需要我”）
    let (sent, frames) = request(&mut admin, 2, json!({"type": "send", "text": "点评 PPI"})).await;
    assert_eq!(sent["ok"], true, "{sent}");
    let frames = until_turn_finished(&mut admin, frames).await;
    let (r, more) = request(&mut admin, 3, json!({"type": "send", "text": "今天吃什么"})).await;
    let card = r["data"]["approval_id"].as_str().unwrap().to_string();
    let is_card = |f: &Value| f["type"] == "alert" && f["alert"]["tag"] == format!("approval:{card}");
    let frames = frames_until(&mut admin, [frames, more].concat(), is_card).await;
    let got = alerts(&frames);
    assert_eq!(got.len(), 1, "只推需要我的：没有回复的通知 {got:?}");
    assert_eq!(got[0]["kind"], "approval");
    assert_eq!(got[0]["title"], "这条消息该交给谁？");
    assert_eq!(got[0]["body"], "今天吃什么");

    let frames = frames_until(&mut phone, Vec::new(), is_card).await;
    let got = alerts(&frames);
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[0]["kind"], "reply");
    assert_eq!(got[0]["title"], "小宏 回复了");
    assert_eq!(got[0]["body"], "CPI 同比上涨 0.3%");
    assert_eq!(got[0]["role_id"], "macro");

    // 在一处处理过，各处都收到撤掉的通知
    let (resolved, frames) = request(
        &mut admin,
        4,
        json!({"type": "resolve_approval", "approval_id": card, "choice": 0}),
    )
    .await;
    assert_eq!(resolved["ok"], true);
    let dismissed = |f: &Value| f["type"] == "dismiss" && f["tag"] == format!("approval:{card}");
    frames_until(&mut admin, frames, dismissed).await;
    frames_until(&mut phone, Vec::new(), dismissed).await;
}

/// 假的推送服务收到的一次推送：路径、请求头、正文。
type Pushes = Arc<std::sync::Mutex<Vec<(String, axum::http::HeaderMap, Vec<u8>)>>>;

/// 起一个假的推送服务：`/push/gone` 回 410，其余回 201。
async fn fake_push_service() -> (std::net::SocketAddr, Pushes) {
    let got: Pushes = Arc::default();
    let seen = got.clone();
    let app = axum::Router::new().route(
        "/push/{id}",
        axum::routing::post(
            move |axum::extract::Path(id): axum::extract::Path<String>,
                  headers: axum::http::HeaderMap,
                  body: axum::body::Bytes| {
                let seen = seen.clone();
                async move {
                    seen.lock().unwrap().push((id.clone(), headers, body.to_vec()));
                    if id == "gone" {
                        axum::http::StatusCode::GONE
                    } else {
                        axum::http::StatusCode::CREATED
                    }
                }
            },
        ),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (addr, got)
}

/// 等假推送服务收到满足条件的推送，返回它的请求头和正文。
async fn wait_push(got: &Pushes, pick: impl Fn(&str, usize) -> bool) -> (axum::http::HeaderMap, Vec<u8>) {
    for _ in 0..100 {
        {
            let list = got.lock().unwrap();
            if let Some((_, h, b)) = list
                .iter()
                .enumerate()
                .find(|(i, (id, _, _))| pick(id, *i))
                .map(|(_, x)| x)
            {
                return (h.clone(), b.clone());
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("没等到推送");
}

/// Web Push（`docs/ip/m2-spec.md` D-33）：按设备的设置推、加密、签名，失效订阅删掉，前台时不推，处理过的盖掉。
#[tokio::test]
async fn web_push_reaches_subscribed_devices() {
    use aws_lc_rs::agreement::{ECDH_P256, PrivateKey};
    use base64::Engine;
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;

    let rules = "rules: [{ id: 数据点评, when: { any: [CPI, PPI] }, to: { role: macro } }]";
    let s = start_with(None, Some(rules)).await;
    s.app.push.allow_loopback_endpoints();
    let (push_addr, got) = fake_push_service().await;
    let mut admin = connect(s.addr, "").await.unwrap();
    let (token, phone_id) = pair_device(&s, &mut admin, "手机").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();

    let (key, _) = request(&mut phone, 1, json!({"type": "push_key"})).await;
    let server_key = key["data"]["public_key"].as_str().unwrap().to_string();
    assert_eq!(b64.decode(&server_key).unwrap().len(), 65);
    let ua = PrivateKey::generate(&ECDH_P256).unwrap();
    let p256dh = b64.encode(ua.compute_public_key().unwrap().as_ref());
    let auth = [3u8; 16];
    for (n, path) in ["phone", "gone"].into_iter().enumerate() {
        let (r, _) = request(
            &mut phone,
            2 + n as u64,
            json!({"type": "subscribe_push", "endpoint": format!("http://{push_addr}/push/{path}"), "p256dh": p256dh, "auth": b64.encode(auth)}),
        )
        .await;
        assert_eq!(r["ok"], true, "{r}");
    }
    let (r, _) = request(
        &mut phone,
        9,
        json!({"type": "subscribe_push", "endpoint": "http://10.0.0.1/push", "p256dh": p256dh, "auth": b64.encode(auth)}),
    )
    .await;
    assert_eq!(r["ok"], false, "内网地址登记不上");
    assert_eq!(s.app.push.count(&phone_id), 2);

    // 来了一张审批卡：推给手机（默认只推需要我的）
    let (r, _) = request(&mut admin, 2, json!({"type": "send", "text": "今天吃什么"})).await;
    let card = r["data"]["approval_id"].as_str().unwrap().to_string();
    let (headers, body) = wait_push(&got, |id, _| id == "phone").await;
    assert_eq!(headers["content-encoding"], "aes128gcm");
    assert_eq!(headers["urgency"], "high");
    assert_eq!(headers["ttl"], "86400");
    assert_eq!(headers["topic"].len(), 32);
    let vapid = headers["authorization"].to_str().unwrap();
    assert!(
        vapid.starts_with("vapid t=") && vapid.ends_with(&format!(", k={server_key}")),
        "{vapid}"
    );
    let payload: Value = serde_json::from_slice(&crate::webpush::tests::decrypt(&body, &ua, &auth)).unwrap();
    assert_eq!(payload["title"], "这条消息该交给谁？");
    assert_eq!(payload["body"], "今天吃什么");
    assert_eq!(payload["tag"], format!("approval:{card}"));
    // 回 410 的订阅被删掉
    for _ in 0..100 {
        if s.app.push.count(&phone_id) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(s.app.push.count(&phone_id), 1);

    // 手机页面在前台：不推
    let (r, _) = request(&mut phone, 10, json!({"type": "presence", "active": true})).await;
    assert_eq!(r["ok"], true);
    let before = got.lock().unwrap().len();
    let (r, frames) = request(&mut admin, 3, json!({"type": "send", "text": "明天吃什么"})).await;
    let second = r["data"]["approval_id"].as_str().unwrap().to_string();
    frames_until(&mut admin, frames, |f| {
        f["type"] == "alert" && f["alert"]["tag"] == format!("approval:{second}")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(got.lock().unwrap().len(), before, "前台时不推");
    request(&mut phone, 11, json!({"type": "presence", "active": false})).await;

    // 第一张卡在控制台处理了：手机上那条被“已在别处处理”盖掉，不响铃
    request(
        &mut admin,
        4,
        json!({"type": "resolve_approval", "approval_id": card, "choice": 0}),
    )
    .await;
    let (_, body) = wait_push(&got, |id, i| id == "phone" && i >= before).await;
    let payload: Value = serde_json::from_slice(&crate::webpush::tests::decrypt(&body, &ua, &auth)).unwrap();
    assert_eq!(payload["title"], "已在别处处理");
    assert_eq!(payload["body"], "这条消息该交给谁？");
    assert_eq!(payload["tag"], format!("approval:{card}"));
    assert_eq!(payload["silent"], true);
}

#[tokio::test]
async fn untrusted_origins_are_rejected_before_upgrade() {
    let s = start(None).await;
    let same = format!("http://{}", s.addr);
    // 控制台自己（同源）照常连上。
    let mut ws = connect_headers(s.addr, "", &[("origin", &same)]).await.unwrap();
    let (r, _) = request(&mut ws, 1, json!({"type": "list_roles"})).await;
    assert_eq!(r["ok"], true);
    // 别的网页、本机别的端口、沙箱 iframe（null）：升级前就 403，拿不到 list_roles。
    let other_port = format!("http://127.0.0.1:{}", s.addr.port().wrapping_add(1));
    for origin in ["http://untrusted.example", other_port.as_str(), "null"] {
        assert_eq!(
            connect_headers(s.addr, "", &[("origin", origin)]).await.err(),
            Some(403),
            "{origin}"
        );
    }
    // DNS rebinding：Host 和 Origin 都是攻击者的域名。
    let host = format!("evil.example:{}", s.addr.port());
    let origin = format!("http://{host}");
    let headers = [("host", host.as_str()), ("origin", origin.as_str())];
    assert_eq!(connect_headers(s.addr, "", &headers).await.err(), Some(403));
    // 不带 Origin 的本机程序不受影响。
    assert!(connect_headers(s.addr, "", &[]).await.is_ok());
}

#[tokio::test]
async fn token_and_origin_are_both_checked() {
    let s = start(Some("s3cret")).await;
    let same = format!("http://{}", s.addr);
    assert_eq!(connect_headers(s.addr, "", &[("origin", &same)]).await.err(), Some(401));
    assert_eq!(
        connect_headers(s.addr, "?token=wrong", &[("origin", &same)])
            .await
            .err(),
        Some(401)
    );
    assert!(
        connect_headers(s.addr, "?token=s3cret", &[("origin", &same)])
            .await
            .is_ok()
    );
    // 令牌对了，来源不对也不行。
    let bad = [("origin", "http://untrusted.example")];
    assert_eq!(connect_headers(s.addr, "?token=s3cret", &bad).await.err(), Some(403));
    // 配了令牌时 Host 不限：反向代理保留 Host 的情形同源即可。
    let kept = [("host", "ip.example.com"), ("origin", "https://ip.example.com")];
    assert!(connect_headers(s.addr, "?token=s3cret", &kept).await.is_ok());
    // 反向代理把 Host 改成上游地址时，对外地址要写进 allowed_origins。
    let proxied = [("origin", "https://ip.example.com")];
    assert_eq!(
        connect_headers(s.addr, "?token=s3cret", &proxied).await.err(),
        Some(403)
    );
}

#[tokio::test]
async fn allowed_origins_from_config() {
    let mut s = start(Some("s3cret")).await;
    let origins = vec![crate::origin::Origin::parse("https://ip.example.com").unwrap()];
    s.app = s.app.clone().with_allowed_origins(origins);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(s.app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    let proxied = [("origin", "https://ip.example.com")];
    assert!(connect_headers(addr, "?token=s3cret", &proxied).await.is_ok());
    assert_eq!(connect_headers(addr, "", &proxied).await.err(), Some(401));
    let bad = [("origin", "https://other.example.com")];
    assert_eq!(connect_headers(addr, "?token=s3cret", &bad).await.err(), Some(403));
    // 配置里写错了，启动前就报出来。
    let text = EXAMPLE.replacen("org_prompt:", "allowed_origins: [ip.example.com]\norg_prompt:", 1);
    let err = Config::from_yaml(&text).unwrap_err().to_string();
    assert!(err.contains("allowed_origins"), "{err}");
}

#[test]
fn push_hosts_from_config() {
    let with = |hosts: &str| EXAMPLE.replacen("org_prompt:", &format!("push: {{ hosts: {hosts} }}\norg_prompt:",), 1);
    let c = Config::from_yaml(&with("[push.example.com, relay.ip-demo.org]")).unwrap();
    assert_eq!(c.push.hosts, ["push.example.com", "relay.ip-demo.org"]);
    for bad in [
        "[https://push.example.com]",
        "[push.example.com:8443]",
        "[push.example.com/w]",
        "[localhost]",
        "[relay.localhost]",
        "[10.0.0.1]",
        "[intranet]",
        "[-bad.example.com]",
        "[user@push.example.com]",
    ] {
        let err = Config::from_yaml(&with(bad)).unwrap_err().to_string();
        assert!(err.contains("push.hosts"), "{bad}: {err}");
    }
}

#[tokio::test]
async fn close_disconnects_sessions() {
    let s = start(None).await;
    let mut ws = connect(s.addr, "").await.unwrap();
    s.app.close();
    let end = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => {}
            }
        }
    })
    .await;
    assert!(end.is_ok(), "关闭后会话应断开");
}

const EXAMPLE: &str = r#"
data_dir: ./data
org_prompt: 结论先行。
sandbox: { mode: none }
endpoints:
  deepseek: { base_url: "https://api.deepseek.com/v1", api_key_env: DEEPSEEK_API_KEY, max_concurrency: 8 }
roles:
  - id: macro
    name: 宏观研究员
    description: 撰写宏观研报。
    model: { default: deepseek/deepseek-chat }
agents:
  - { id: macro-1, role: macro, name: 小宏 }
  - { id: macro-2, role: macro, name: 小观, tools: false }
"#;

#[test]
fn parses_example_config() {
    let c = Config::from_yaml(EXAMPLE).unwrap();
    assert_eq!(c.agents.len(), 2);
    assert!(c.agents[0].tools && !c.agents[1].tools);
    assert_eq!(c.endpoints["deepseek"].max_concurrency, Some(8));
    // 没写 memory 时默认开，所有岗位都开。
    assert!(c.memory.enabled && c.memory.summary_max_chars == 10_000);
    assert!(c.memory.enabled_for(&"macro".into()) && c.memory.enabled_for(&"ops".into()));
    // 只写 roles 不写 enabled：只对列出的岗位开。
    let some = EXAMPLE.replacen("org_prompt:", "memory: { roles: [macro] }\norg_prompt:", 1);
    let c = Config::from_yaml(&some).unwrap();
    assert!(c.memory.enabled_for(&"macro".into()) && !c.memory.enabled_for(&"ops".into()));
    // 写 enabled: false 关掉。
    let off = EXAMPLE.replacen("org_prompt:", "memory: { enabled: false }\norg_prompt:", 1);
    let c = Config::from_yaml(&off).unwrap();
    assert!(!c.memory.enabled && !c.memory.enabled_for(&"macro".into()));
    // 没写 utc_offset 时按 UTC 显示时间；写了就换成分钟数。
    assert_eq!(c.utc_offset_minutes().unwrap(), 0);
    for (offset, minutes) in [("+08:00", 480), ("-05:30", -330), ("UTC", 0)] {
        let text = EXAMPLE.replacen("org_prompt:", &format!("utc_offset: \"{offset}\"\norg_prompt:"), 1);
        assert_eq!(
            Config::from_yaml(&text).unwrap().utc_offset_minutes().unwrap(),
            minutes,
            "{offset}"
        );
    }
}

#[test]
fn rejects_inconsistent_config() {
    for (from, to, why) in [
        ("deepseek/deepseek-chat", "openai/gpt", "未定义的端点"),
        ("deepseek/deepseek-chat", "deepseek-chat", "缺少端点前缀"),
        (
            "{ id: macro-1, role: macro",
            "{ id: macro-2, role: macro",
            "重复的员工 id",
        ),
        ("{ id: macro-1, role: macro", "{ id: macro-9, role: ops", "不存在的岗位"),
        ("{ id: macro-1,", "{ id: ../etc,", "不安全的员工 id"),
        ("org_prompt:", "org_promt:", "拼错的字段"),
        (
            "org_prompt:",
            "memory: { enabled: true, roles: [nobody] }\norg_prompt:",
            "memory.roles 里不存在的岗位",
        ),
        (
            "org_prompt:",
            "memory: { enable: true }\norg_prompt:",
            "memory 里拼错的字段",
        ),
        (
            "org_prompt:",
            "memory: { enabled: true, extract_model: nowhere/m }\norg_prompt:",
            "memory.extract_model 用了没定义的端点",
        ),
        (
            "org_prompt:",
            "utc_offset: \"8\"\norg_prompt:",
            "utc_offset 少了符号和分钟",
        ),
        (
            "org_prompt:",
            "utc_offset: \"+25:00\"\norg_prompt:",
            "utc_offset 超出范围",
        ),
    ] {
        let text = EXAMPLE.replacen(from, to, 1);
        assert!(Config::from_yaml(&text).is_err(), "{why} 应被拒绝");
    }
}

#[test]
fn team_context_servers_carry_one_roles_token() {
    let with = |team: &str, server_roles: &str| {
        EXAMPLE.replacen(
            "org_prompt:",
            &format!(
                "mcp_servers:\n  tcms-macro: {{ url: \"http://127.0.0.1:7341/mcp\", bearer_token_env: TCMS_TOKEN_MACRO{server_roles} }}\n\
                 team_context:\n{team}\norg_prompt:"
            ),
            1,
        )
    };
    let ok = with(
        "  roles:\n    macro: { server: tcms-macro, role: macro }",
        ", roles: [macro]",
    );
    let c = Config::from_yaml(&ok).unwrap();
    assert_eq!(c.team_context.budget_tokens, 4000, "预算默认 4000");
    assert_eq!(c.team_context.roles[&"macro".into()].server, "tcms-macro");
    assert!(
        !c.team_context.roles[&"macro".into()].share_memory,
        "默认不把岗位记忆提给团队"
    );
    // 没写 team_context 时谁都不接。
    assert!(Config::from_yaml(EXAMPLE).unwrap().team_context.roles.is_empty());
    let share = with(
        "  roles:\n    macro: { server: tcms-macro, role: macro, team: research, share_memory: true }",
        ", roles: [macro]",
    );
    assert!(Config::from_yaml(&share).unwrap().team_context.roles[&"macro".into()].share_memory);
    let memory_off = share.replacen("org_prompt:", "memory:\n  enabled: false\norg_prompt:", 1);
    for (text, why) in [
        (
            with("  roles:\n    macro: { server: tcms-macro }", ""),
            "带岗位令牌的服务器没限定岗位，别的岗位也能用",
        ),
        (
            with("  roles:\n    macro: { server: tcms-ops }", ", roles: [macro]"),
            "服务器不在 mcp_servers 里",
        ),
        (
            with("  roles:\n    nobody: { server: tcms-macro }", ", roles: [macro]"),
            "不存在的岗位",
        ),
        (
            with(
                "  budget_tokens: 50\n  roles:\n    macro: { server: tcms-macro }",
                ", roles: [macro]",
            ),
            "预算太小",
        ),
        (
            with("  roles:\n    macro: { sever: tcms-macro }", ", roles: [macro]"),
            "拼错的字段",
        ),
        (
            with(
                "  roles:\n    macro: { server: tcms-macro, share_memory: true }",
                ", roles: [macro]",
            ),
            "提给团队但没写是哪个团队",
        ),
        (memory_off, "提给团队但没开岗位记忆"),
    ] {
        assert!(Config::from_yaml(&text).is_err(), "{why} 应被拒绝");
    }
}

/// 示例配置里注释掉的团队上下文写法，去掉注释以后也要能通过检查。
#[test]
fn shipped_team_context_example_is_valid() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ip.example.yaml");
    let shipped = std::fs::read_to_string(path).unwrap();
    let mut block = false;
    let text: String = shipped
        .lines()
        .map(|line| {
            let t = line.trim_start();
            let indent = &line[..line.len() - t.len()];
            if t.starts_with("# tcms-macro:") || t == "# team_context:" {
                block = true;
            } else if !t.starts_with("#   ") {
                block = false;
            }
            if block {
                format!("{indent}{}\n", &t[2..])
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    let c = Config::from_yaml(&text).unwrap();
    let team = &c.team_context.roles[&"macro-researcher".into()];
    assert_eq!(team.server, "tcms-macro");
    assert_eq!(team.role.as_deref(), Some("macro"));
    assert!(c.mcp_servers.contains_key("tcms-macro"));
}

#[tokio::test]
async fn builds_app_from_config_without_secrets_leaking_into_yaml() {
    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    let text = EXAMPLE.replace(
        "api_key_env: DEEPSEEK_API_KEY, ",
        "api_key_env: IP_TEST_KEY_THAT_IS_NOT_SET, ",
    );
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    assert_eq!(c.data_dir, dir.path().join("./data"));
    let err = App::from_config(&c).await.err().expect("缺少密钥应报错");
    assert!(format!("{err:#}").contains("IP_TEST_KEY_THAT_IS_NOT_SET"), "{err:#}");

    let text = EXAMPLE.replace("api_key_env: DEEPSEEK_API_KEY, ", "");
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    assert_eq!(app.runtime().agents().len(), 2);
    assert!(dir.path().join("data/workspaces/macro-1").is_dir());
    assert!(!dir.path().join("data/workspaces/macro-2").exists());
    drop(app);

    // 指定工作目录：相对路径按配置文件所在目录换算；目录不存在时启动报错。
    let text = text.replace(
        "{ id: macro-1, role: macro, name: 小宏 }",
        "{ id: macro-1, role: macro, name: 小宏, workspace: proj }",
    );
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    assert_eq!(
        c.agents[0].workspace.as_deref(),
        Some(dir.path().join("proj").as_path())
    );
    let err = App::from_config(&c).await.err().expect("工作目录不存在应报错");
    assert!(format!("{err:#}").contains("工作目录"), "{err:#}");
    std::fs::create_dir(dir.path().join("proj")).unwrap();
    App::from_config(&c).await.unwrap();
}

/// 只读的模型槽列表和员工的能力（D-53）：列端点、能填的模型、配没配价格、谁在用，员工带上有没有工具；
/// 不带端点地址、读 key 的环境变量名和 key 本身。
#[tokio::test]
async fn model_slots_and_agent_capabilities_leak_no_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    // 用一定设了的 PATH 当 key 的环境变量：它的名字和值都不该出现在回复里。
    let key = std::env::var("PATH").unwrap();
    assert!(key.len() > 8);
    let text = EXAMPLE
        .replace(
            "api_key_env: DEEPSEEK_API_KEY, max_concurrency: 8 }",
            "api_key_env: PATH, max_concurrency: 8, images: true, \
             prices: { deepseek-reasoner: { input: 0.5, output: 2.0 } } }\n  \
             local: { base_url: \"http://user:pass@10.0.0.5:8000/v1\" }",
        )
        .replace(
            "model: { default: deepseek/deepseek-chat }",
            "model: { default: deepseek/deepseek-chat, escalate: deepseek/deepseek-reasoner }",
        )
        .replace(
            "  - { id: macro-2, role: macro, name: 小观, tools: false }",
            "  - { id: macro-2, role: macro, name: 小观, tools: false }\n  \
             - { id: macro-3, role: macro, name: 小兵, tools: false, lead: macro-1, model: local/qwen }",
        );
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    let mut ws = connect(addr, "").await.unwrap();

    let (r, _) = request(&mut ws, 1, json!({"type": "list_model_slots"})).await;
    assert_eq!(
        r["data"],
        json!([
            {
                "name": "deepseek",
                "images": true,
                "max_concurrency": 8,
                "models": [
                    {"model": "deepseek/deepseek-chat", "priced": false, "roles": ["macro"], "agents": []},
                    {"model": "deepseek/deepseek-reasoner", "priced": true, "roles": ["macro"], "agents": []},
                ],
            },
            {
                "name": "local",
                "images": false,
                "max_concurrency": 16,
                "models": [{"model": "local/qwen", "priced": false, "roles": [], "agents": ["macro-3"]}],
            },
        ]),
        "{r}"
    );
    let (agents, _) = request(&mut ws, 2, json!({"type": "list_agents"})).await;
    let (spend, _) = request(&mut ws, 3, json!({"type": "spend_today"})).await;
    for text in [r.to_string(), agents.to_string(), spend.to_string()] {
        for secret in [key.as_str(), "PATH", "10.0.0.5", "user:pass", "base_url", "api_key"] {
            assert!(!text.contains(secret), "回复里不该有 {secret}：{text}");
        }
    }
    // ip.yaml 没写 max_concurrency 的端点按默认的 16 个限流，回报的就是 16。
    // 小宏有工具，小观、小兵没有；都没有外部引擎和 MCP 服务器，这几项不带。
    assert_eq!(agents["data"][0]["id"], "macro-1");
    assert_eq!(agents["data"][0]["tools_enabled"], true, "{agents}");
    for a in agents["data"].as_array().unwrap() {
        assert!(a.get("engine_kind").is_none() && a.get("mcp_servers").is_none(), "{a}");
    }
    assert!(agents["data"][1].get("tools_enabled").is_none(), "{agents}");
    assert!(
        spend["data"].get("by_agent").is_none(),
        "今天还没人干过活，不带：{spend}"
    );
    drop(ws);
    app.shutdown().await;
}

/// backlog E-4：一个 MCP 服务器连不上时，服务照常启动，员工都在，只是用不了它的工具。
#[tokio::test]
async fn app_starts_when_an_mcp_server_is_unreachable() {
    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    let text = EXAMPLE.replace("api_key_env: DEEPSEEK_API_KEY, ", "").replacen(
        "agents:",
        "mcp_servers:\n  broken: { command: /nonexistent/mcp-server, roles: [macro] }\n  \
         nokey: { command: \"true\", env_from: { TOKEN: IP_TEST_SURELY_UNSET_VAR } }\nagents:",
        1,
    );
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    assert_eq!(app.runtime().agents().len(), 2);
    let hub = app.mcp.as_ref().unwrap();
    let down = hub.unavailable();
    let names: Vec<&str> = down.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, ["broken", "nokey"]);
    // 命令不存在的在后台重连；密钥没设的不重连。
    assert!(down[0].reconnecting && !down[1].reconnecting);
    assert!(hub.specs_for(&"macro".into()).is_empty());
}

#[test]
fn shipped_example_config_is_valid() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ip.example.yaml");
    let c = Config::load(&path).unwrap();
    // 协调员显式标了 coordinator，App 不用再按名字猜太阳。
    let org = c.org();
    assert_eq!(org.coordinator().map(|r| r.id.as_str()), Some("coordinator"));
    assert_eq!(org.roles.iter().filter(|r| r.coordinator).count(), 1);
    // 示例数据源随仓库一起提供，路径按配置文件所在目录换算后能打开。
    let data = ip_data::DataHub::open(&c.data_sources, std::path::Path::new("/nonexistent")).unwrap();
    assert!(!data.specs_for(&"macro-researcher".into()).is_empty());
    assert!(data.specs_for(&"ops-tester".into()).is_empty());
}

#[tokio::test]
async fn serves_embedded_console() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let s = start(None).await;
    for (path, expect) in [
        ("/", "200"),
        ("/assets/app.js", "200"),
        ("/assets/style.css", "200"),
        ("/assets/markdown.js", "200"),
        ("/assets/attachments.js", "200"),
        ("/assets/icon-192.png", "200"),
        ("/manifest.webmanifest", "200"),
        ("/sw.js", "200"),
        ("/assets/nope.js", "404"),
    ] {
        let mut stream = tokio::net::TcpStream::connect(s.addr).await.unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        // 图标是二进制，按字节读再转成文字看响应头。
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        let response = String::from_utf8_lossy(&raw);
        assert!(
            response.starts_with(&format!("HTTP/1.1 {expect}")),
            "{path}: {response}"
        );
        if expect == "200" {
            assert!(
                response.contains("content-security-policy: default-src 'self'"),
                "{path}"
            );
        }
    }
}

#[tokio::test]
async fn lists_and_reads_reports() {
    let s = start(None).await;
    let mut ws = connect(s.addr, "").await.unwrap();
    let (list, _) = request(&mut ws, 1, json!({"type": "list_reports", "agent_id": "macro-1"})).await;
    assert_eq!(list["ok"], true, "{list}");
    assert_eq!(list["data"][0]["path"], "reports/2026-11-16-cpi.md");
    let (all, _) = request(&mut ws, 2, json!({"type": "list_reports"})).await;
    assert_eq!(all["data"].as_array().unwrap().len(), 1);

    let (report, _) = request(
        &mut ws,
        3,
        json!({"type": "read_report", "agent_id": "macro-1", "path": "reports/2026-11-16-cpi.md"}),
    )
    .await;
    assert_eq!(report["data"]["text"], "# CPI\n\n同比 2.9%");
    assert_eq!(report["data"]["truncated"], false);

    let (bad, _) = request(
        &mut ws,
        4,
        json!({"type": "read_report", "agent_id": "macro-1", "path": "reports/../ip.db"}),
    )
    .await;
    assert_eq!(bad["ok"], false);
}

#[tokio::test]
async fn send_without_agent_follows_router() {
    let rules = "rules: [{ id: 数据点评, when: { any: [CPI, PPI] }, to: { role: macro } }]";
    let s = start_with(None, Some(rules)).await;
    let mut ws = connect(s.addr, "").await.unwrap();

    let (preview, _) = request(&mut ws, 1, json!({"type": "route", "text": "看下 CPI"})).await;
    assert_eq!(preview["data"]["kind"], "routed");
    assert_eq!(preview["data"]["reason"], "命中规则「数据点评」：含「CPI」");

    let (sent, _) = request(&mut ws, 2, json!({"type": "send", "text": "点评 PPI"})).await;
    assert_eq!(sent["ok"], true, "{sent}");
    assert_eq!(sent["data"]["agent_id"], "macro-1");
    assert_eq!(sent["data"]["decision"]["role"], "macro");

    // 没有规则命中：消息先写进对话，建一张审批卡片等人选岗位。
    let (r, _) = request(
        &mut ws,
        3,
        json!({"type": "send", "text": "今天吃什么", "author": "张三"}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(r["data"]["agent_id"].is_null());
    assert_eq!(r["data"]["decision"]["kind"], "needs_human");
    let card = r["data"]["approval_id"].as_str().unwrap().to_string();
    let thread = r["data"]["message"]["thread_id"].as_str().unwrap().to_string();

    let (cards, _) = request(&mut ws, 5, json!({"type": "list_approvals", "pending_only": true})).await;
    assert_eq!(cards["data"][0]["id"], card.as_str());
    assert_eq!(cards["data"][0]["options"][0]["label"], "宏观研究员");

    let (resolved, mut events) = request(
        &mut ws,
        6,
        json!({"type": "resolve_approval", "approval_id": card, "choice": 0, "author": "李四"}),
    )
    .await;
    assert_eq!(resolved["ok"], true, "{resolved}");
    assert_eq!(resolved["data"]["state"]["by"], "李四");
    while !events
        .iter()
        .any(|e| e["event"]["type"] == "turn_finished" && e["event"]["thread_id"] == thread.as_str())
    {
        events.push(next_json(&mut ws).await);
    }
    let (again, _) = request(
        &mut ws,
        7,
        json!({"type": "resolve_approval", "approval_id": card, "choice": 0}),
    )
    .await;
    assert_eq!(again["ok"], false, "同一张卡片只能选一次");

    let (history, _) = request(&mut ws, 8, json!({"type": "history", "thread_id": thread})).await;
    let kinds: Vec<&str> = history["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["author"]["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["human", "system", "agent"]);

    let (rules, _) = request(&mut ws, 4, json!({"type": "list_rules"})).await;
    assert_eq!(rules["data"]["spec"]["rules"][0]["id"], "数据点评");
    assert_eq!(rules["data"]["spec"]["fallback"], "ask");
    assert_eq!(rules["data"]["from_console"], false);

    // 人在卡片上选了岗位 → 生成一条规则草案，等人审核。
    let (drafts, _) = request(&mut ws, 9, json!({"type": "list_rule_drafts"})).await;
    let draft = drafts["data"][0].clone();
    assert_eq!(draft["rule"]["to"]["role"], "macro", "{drafts}");
    assert_eq!(draft["rule"]["when"]["any"], json!(["今天吃"]));
    assert!(
        draft["source"]
            .as_str()
            .unwrap()
            .starts_with("李四 把「今天吃什么」交给了"),
        "{draft}"
    );

    // 写错的规则被拒绝，原规则不变。
    let mut bad = rules["data"]["spec"].clone();
    bad["rules"][0]["to"]["role"] = "nobody".into();
    let (r, _) = request(&mut ws, 10, json!({"type": "save_rules", "spec": bad})).await;
    assert_eq!(r["ok"], false, "{r}");

    // 采纳草案：加进规则保存，立即生效，草案移除。
    let mut spec = rules["data"]["spec"].clone();
    spec["rules"].as_array_mut().unwrap().push(draft["rule"].clone());
    let (r, _) = request(
        &mut ws,
        11,
        json!({"type": "save_rules", "spec": spec, "accepted_draft": draft["id"]}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    let (preview, _) = request(&mut ws, 12, json!({"type": "route", "text": "今天吃火锅"})).await;
    assert_eq!(preview["data"]["kind"], "routed", "{preview}");
    let (drafts, _) = request(&mut ws, 13, json!({"type": "list_rule_drafts"})).await;
    assert_eq!(drafts["data"], json!([]));
    let (rules, _) = request(&mut ws, 14, json!({"type": "list_rules"})).await;
    assert_eq!(rules["data"]["from_console"], true);

    // 重启后沿用控制台保存的规则。
    let store = ip_store::testing::store_at(s._dir.path().join("ip.db")).await;
    let runtime = Runtime::new(store, ModelRegistry::new(), RuntimeConfig::default());
    for a in s.app.runtime().agents() {
        let role = s.app.org().roles[0].clone();
        runtime
            .spawn_agent(AgentSetup {
                agent: a,
                role,
                toolbox: None,
                mcp: None,
                data: None,
                engine: None,
            })
            .unwrap();
    }
    let restarted = App::new(runtime, (*s.app.org()).clone(), None);
    crate::rules::load_saved(&restarted).await;
    assert_eq!(restarted.router().spec().rules.len(), 2);
}

#[tokio::test]
async fn tasks_create_update_and_list() {
    let s = start(None).await;
    let mut ws = connect(s.addr, "").await.unwrap();
    let (t, events) = request(
        &mut ws,
        1,
        json!({"type": "create_task", "title": "写 10 月 CPI 点评", "assignee": "macro-1", "author": "张三"}),
    )
    .await;
    assert_eq!(t["ok"], true, "{t}");
    assert_eq!(t["data"]["role"], "macro", "只给负责人时岗位取他的岗位");
    assert_eq!(t["data"]["status"], "open");
    let id = t["data"]["id"].as_str().unwrap().to_string();
    let _ = events;

    // 受阻计时（D-48）：变成受阻时记下，改标题、截止时间不变，解除受阻时清掉。
    let (b, _) = request(
        &mut ws,
        20,
        json!({"type": "update_task", "task_id": id, "status": "blocked", "result": "缺数据"}),
    )
    .await;
    let since = b["data"]["blocked_since_ms"]
        .as_i64()
        .expect("受阻时有 blocked_since_ms");
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let (e, _) = request(
        &mut ws,
        21,
        json!({"type": "update_task", "task_id": id, "title": " 写 10 月 CPI 点评（改） ", "due_ms": 1_900_000_000_000_i64}),
    )
    .await;
    assert_eq!(e["data"]["title"], "写 10 月 CPI 点评（改）", "{e}");
    assert_eq!(e["data"]["due_ms"], 1_900_000_000_000_i64);
    assert_eq!(e["data"]["blocked_since_ms"], since, "改标题不重置受阻计时");
    assert!(e["data"]["updated_at_ms"].as_i64().unwrap() > since);
    let (e, _) = request(
        &mut ws,
        22,
        json!({"type": "update_task", "task_id": id, "clear_due": true, "status": "in_progress"}),
    )
    .await;
    assert!(e["data"]["due_ms"].is_null(), "{e}");
    assert!(e["data"].get("blocked_since_ms").is_none(), "解除受阻时清掉：{e}");
    for bad in [
        json!({"type": "update_task", "task_id": id, "title": "  "}),
        json!({"type": "update_task", "task_id": id, "due_ms": 1, "clear_due": true}),
    ] {
        let (r, _) = request(&mut ws, 23, bad.clone()).await;
        assert_eq!(r["ok"], false, "{bad}");
    }

    let (u, _) = request(
        &mut ws,
        2,
        json!({"type": "update_task", "task_id": id, "status": "done"}),
    )
    .await;
    assert_eq!(u["data"]["status"], "done");
    let (open, _) = request(&mut ws, 3, json!({"type": "list_tasks", "open_only": true})).await;
    assert!(open["data"].as_array().unwrap().is_empty());
    let (all, _) = request(&mut ws, 4, json!({"type": "list_tasks"})).await;
    assert_eq!(all["data"][0]["title"], "写 10 月 CPI 点评（改）");

    for bad in [
        json!({"type": "create_task", "title": " "}),
        json!({"type": "create_task", "title": "x", "assignee": "ghost"}),
        json!({"type": "create_task", "title": "x", "role": "nope"}),
        json!({"type": "update_task", "task_id": "missing", "status": "done"}),
    ] {
        let (r, _) = request(&mut ws, 9, bad.clone()).await;
        assert_eq!(r["ok"], false, "{bad}");
    }
}

#[tokio::test]
async fn agent_question_card_wakes_the_agent_when_answered() {
    let ask = ip_models::ToolCall {
        id: "c1".into(),
        name: "ask_human".into(),
        arguments: json!({
            "question": "研报先写 CPI 还是 PPI？",
            "options": [
                {"label": "CPI", "consequence": "先写消费端"},
                {"label": "PPI", "consequence": "先写生产端"}
            ],
            "recommended": 0,
            "reason": "CPI 明天公布"
        })
        .to_string(),
    };
    let turns = vec![
        ScriptedTurn::ToolCalls(vec![ask]),
        ScriptedTurn::Text("好的，等你决定".into()),
        ScriptedTurn::Text("开始写 PPI".into()),
    ];
    let s = start_scripted(None, None, turns).await;
    let mut ws = connect(s.addr, "").await.unwrap();
    let (sent, mut events) = request(
        &mut ws,
        1,
        json!({"type": "send", "agent_id": "macro-1", "text": "写本周研报"}),
    )
    .await;
    let thread = sent["data"]["message"]["thread_id"].as_str().unwrap().to_string();
    let card = loop {
        if let Some(e) = events.iter().find(|e| e["event"]["type"] == "approval_changed") {
            break e["event"]["approval"].clone();
        }
        events.push(next_json(&mut ws).await);
    };
    assert_eq!(card["subject"]["kind"], "agent_question");
    assert_eq!(card["subject"]["agent_id"], "macro-1");
    assert_eq!(card["recommended"], 0);
    while !events.iter().any(|e| e["event"]["type"] == "turn_finished") {
        events.push(next_json(&mut ws).await);
    }

    let (r, mut events) = request(
        &mut ws,
        2,
        json!({"type": "resolve_approval", "approval_id": card["id"], "choice": 1, "author": "李四"}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    while !events.iter().any(|e| e["event"]["type"] == "turn_finished") {
        events.push(next_json(&mut ws).await);
    }
    let (history, _) = request(&mut ws, 3, json!({"type": "history", "thread_id": thread})).await;
    let texts: Vec<&str> = history["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["body"]["text"].as_str())
        .collect();
    assert_eq!(
        texts,
        [
            "写本周研报",
            "好的，等你决定",
            "李四 回答了「研报先写 CPI 还是 PPI？」：选「PPI」",
            "开始写 PPI"
        ]
    );
    // 只有系统写的选定说明带类型；人和员工的消息不带这个字段。
    let notices: Vec<&serde_json::Value> = history["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m.get("notice"))
        .collect();
    assert_eq!(notices, [&json!("approval_answer")]);
}

#[tokio::test]
async fn rule_drafts_can_be_dismissed() {
    let s = start(None).await;
    let human = ip_core::Author::human("张三");
    let d = crate::rules::draft_from_override(&s.app, "服务器又挂了", &"macro".into(), &human)
        .await
        .unwrap()
        .unwrap();
    // 同样的草案不重复生成。
    assert!(
        crate::rules::draft_from_override(&s.app, "服务器又挂了", &"macro".into(), &human)
            .await
            .unwrap()
            .is_none()
    );
    let mut ws = connect(s.addr, "").await.unwrap();
    let (r, _) = request(&mut ws, 1, json!({"type": "dismiss_rule_draft", "draft_id": d.id})).await;
    assert_eq!(r["data"], json!([]), "{r}");
    let (r, _) = request(&mut ws, 2, json!({"type": "dismiss_rule_draft", "draft_id": "nope"})).await;
    assert_eq!(r["ok"], false);
}

#[tokio::test]
async fn semantic_matching_routes_or_recommends() {
    let rules = r#"
rules: [{ id: 数据点评, when: { any: [CPI] }, to: { role: macro } }]
semantic: { model: fake/judge, min_confidence: 0.7 }
"#;
    let turns = vec![
        ScriptedTurn::Text(r#"{"role": "macro", "confidence": 0.9, "reason": "问的是利率"}"#.into()),
        ScriptedTurn::Text("好的，结论如下：```json\n{\"role\": \"宏观研究员\", \"confidence\": 0.4}\n```".into()),
        ScriptedTurn::Text("我不确定".into()),
        ScriptedTurn::Text(r#"{"role": "macro", "confidence": 0.5, "reason": "可能和经济有关"}"#.into()),
    ];
    let s = start_scripted(None, Some(rules), turns).await;
    let mut ws = connect(s.addr, "").await.unwrap();

    // 规则命中时不问模型。
    let (r, _) = request(&mut ws, 1, json!({"type": "route", "text": "看下 CPI"})).await;
    assert_eq!(r["data"]["by"], "rule", "{r}");

    let (r, _) = request(&mut ws, 2, json!({"type": "route", "text": "美联储今晚会降息吗"})).await;
    assert_eq!(r["data"]["kind"], "routed", "{r}");
    assert_eq!(r["data"]["by"], "semantic");
    assert_eq!(r["data"]["role"], "macro");
    assert!(r["data"]["reason"].as_str().unwrap().contains("问的是利率"));

    // 把握不够：交给人，但带上推荐；显示名也认。
    let (r, _) = request(&mut ws, 3, json!({"type": "route", "text": "看看这个"})).await;
    assert_eq!(r["data"]["kind"], "needs_human", "{r}");
    assert_eq!(r["data"]["suggested"], "macro");

    // 回答没法解析：走兜底，说明原因。
    let (r, _) = request(&mut ws, 4, json!({"type": "route", "text": "随便"})).await;
    assert_eq!(r["data"]["kind"], "needs_human", "{r}");
    assert!(r["data"]["suggested"].is_null());
    assert!(r["data"]["reason"].as_str().unwrap().contains("语义匹配失败"));

    // 问了模型三次，费用记在“自动分派”名下，不算到岗位上。
    let (spend, _) = request(&mut ws, 40, json!({"type": "spend_today"})).await;
    let usd = spend["data"]["routing_usd"].as_f64().unwrap();
    assert!((usd - 0.003).abs() < 1e-9, "{spend}");
    assert_eq!(spend["data"]["roles"], json!({}));
    assert_eq!(spend["data"]["date"].as_str().unwrap().len(), 10);

    // 发消息时把握不够：审批卡片上把模型的判断标为推荐项。
    let (r, _) = request(&mut ws, 5, json!({"type": "send", "text": "最近经济怎么样"})).await;
    assert_eq!(r["data"]["decision"]["kind"], "needs_human", "{r}");
    let (cards, _) = request(&mut ws, 6, json!({"type": "list_approvals", "pending_only": true})).await;
    assert_eq!(cards["data"][0]["recommended"], 0, "{cards}");
}

#[test]
fn budgets_need_prices() {
    let with_budget = EXAMPLE.replace(
        "    model: { default: deepseek/deepseek-chat }",
        "    model: { default: deepseek/deepseek-chat }\n    budget_per_day_usd: 5",
    );
    let err = Config::from_yaml(&with_budget).err().unwrap().to_string();
    assert!(err.contains("没有在端点的 prices 里配置价格"), "{err}");

    let priced = with_budget.replace(
        "max_concurrency: 8 }",
        "max_concurrency: 8, prices: { deepseek-chat: { input: 0.27, cached_input: 0.07, output: 1.1 } } }",
    );
    let c = Config::from_yaml(&priced).unwrap();
    let p = c.price("deepseek/deepseek-chat").unwrap();
    assert_eq!((p.input, p.cached_input, p.output), (0.27, Some(0.07), 1.1));
    assert!(Config::from_yaml(&priced.replace("input: 0.27", "input: -1")).is_err());
}

/// 验收手册（docs/ip/m2-acceptance.md）里的说法，按示例配置的路由规则分派到手册写的岗位。
/// 改了示例规则或手册时，这里会提醒两边保持一致。
#[test]
fn acceptance_runbook_phrases_route_as_described() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ip.example.yaml");
    let router = Config::load(&path).unwrap().router().unwrap();
    for (text, role) in [
        ("点评一下本月 CPI", "macro-researcher"),
        (
            "下周一投资例会要一页材料：这周国内物价和工业品价格怎么走",
            "coordinator",
        ),
        ("帮我准备一下下周的会", "coordinator"),
        ("ops-demo 的测试报错了，帮忙修一下", "ops-tester"),
        ("把周四评审会的会议记录整理成纪要", "doc-writer"),
        ("写一份上周的宏观周报", "coordinator"),
        ("把这三张 CPI、PMI、M2 表合并成一张月度表", "data-organizer"),
        ("宏观组和市场部两份表的美国 CPI 对不上，帮我对一下", "data-organizer"),
        ("取一下最新的 CPI 写个研报，几张表附在后面", "macro-researcher"),
        ("给官网做一次SEO体检", "seo-specialist"),
        ("写一份上周的自然搜索周报", "seo-specialist"),
        ("看看 AI 回答里有没有提到我们，做个GEO监测", "seo-specialist"),
        ("把已签的合同做成合同台账，列出年底前要续约的", "legal-assistant"),
        ("这份合同草案的违约金条款能不能签？", "legal-assistant"),
        ("把各岗位的评测记录整理成 SFT 数据，记得去重", "post-training-engineer"),
        ("算一下 LLM 判分器和人工判分的一致率", "post-training-engineer"),
        ("给数据整理岗位出一份小模型后训练方案", "post-training-engineer"),
        ("把八年级小测判分", "math-teacher"),
        ("周报的措辞再微调一下", "doc-writer"),
        ("这个 32B 模型部署要几张卡，显存够不够", "ai-infra"),
        ("看下这几组压测结果，哪组满足 SLO", "ai-infra"),
        ("算一下上周网关用量和各团队的 token 成本", "ai-infra"),
        ("推理服务压测时报错了，帮忙看看", "ops-tester"),
        ("把这几张单据做成记账凭证", "finance"),
        ("做一下 10 月的月结，出科目余额表和利润表", "finance"),
        ("测算一下 11 月要交多少增值税", "finance"),
        ("把这两份销售表合并成一张", "data-organizer"),
    ] {
        let decision = router.route(ip_router::RouteInput {
            text,
            author: Some("张三"),
            via: Some("slack:U1"),
        });
        match decision {
            ip_router::Decision::Routed { role: got, .. } => assert_eq!(got.as_str(), role, "{text}"),
            other => panic!("{text}：{other:?}"),
        }
    }
}

/// 推送事件（D-52）：一轮结束时费用先于结束事件推来；员工的报告变了才推 `reports_changed`；
/// 定时任务跑了一次推 `schedules_changed`。
#[tokio::test]
async fn turn_ends_push_spend_reports_and_schedules() {
    let schedules = r#"
- id: weekly
  cron: "0 9 * * 1"
  to: { role: macro }
  text: 写本周宏观周报
"#;
    let s = start_with_schedules(None, None, Some(schedules), vec![ScriptedTurn::Text("好".into())]).await;
    let mut ws = connect(s.addr, "").await.unwrap();

    /// 发一条消息给小宏，收事件直到这一轮结束，回途中的事件类型和事件。
    async fn one_turn(ws: &mut Ws, id: u64) -> Vec<Value> {
        let (r, mut seen) = request(
            ws,
            id,
            json!({"type": "send", "agent_id": "macro-1", "text": "看下 CPI"}),
        )
        .await;
        assert_eq!(r["ok"], true, "{r}");
        loop {
            if seen
                .iter()
                .any(|v| v["type"] == "event" && v["event"]["type"] == "turn_finished")
            {
                return seen
                    .into_iter()
                    .filter(|v| v["type"] == "event")
                    .map(|v| v["event"].clone())
                    .collect();
            }
            seen.push(next_json(ws).await);
        }
    }

    // 第一轮：费用在 turn_finished 之前；小宏已有一份报告，第一次看到就推。
    let events = one_turn(&mut ws, 1).await;
    let kinds: Vec<&str> = events.iter().map(|e| e["type"].as_str().unwrap()).collect();
    let spend = kinds.iter().position(|k| *k == "spend_changed").expect("推了费用");
    let finished = kinds.iter().position(|k| *k == "turn_finished").unwrap();
    assert!(spend < finished, "费用先于结束事件：{kinds:?}");
    assert_eq!(
        events[spend]["spend"]["tokens"]["macro"]["prompt_tokens"], 1000,
        "{}",
        events[spend]
    );
    // 按员工的账（D-53）也在里面：模型没标价，只有 token。
    assert_eq!(
        events[spend]["spend"]["by_agent"]["macro-1"],
        json!({"usd": 0.0, "tokens": {"prompt_tokens": 1000, "completion_tokens": 0, "cached_tokens": 0, "cache_write_tokens": 0}}),
        "{}",
        events[spend]
    );
    let reports = wait_event(&mut ws, "reports_changed").await;
    assert_eq!(reports["agent_id"], "macro-1");
    assert_eq!(reports["reports"][0]["path"], "reports/2026-11-16-cpi.md");

    // 第二轮之前员工的工作目录里多了一份：结束后推两份。
    std::fs::write(s._dir.path().join("ws-macro-1/reports/2026-11-17-ppi.md"), "# PPI").unwrap();
    one_turn(&mut ws, 2).await;
    let reports = wait_event(&mut ws, "reports_changed").await;
    let paths: Vec<&str> = reports["reports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths.len(), 2, "{reports}");
    assert!(paths.contains(&"reports/2026-11-17-ppi.md"), "{reports}");

    // 第三轮报告没变：不推。用紧接着的定时任务事件作分界：它之前不该有 reports_changed。
    let mut seen = one_turn(&mut ws, 3).await;
    let (r, frames) = request(&mut ws, 4, json!({"type": "run_schedule", "schedule_id": "weekly"})).await;
    assert_eq!(r["ok"], true, "{r}");
    seen.extend(
        frames
            .into_iter()
            .filter(|v| v["type"] == "event")
            .map(|v| v["event"].clone()),
    );
    loop {
        if seen.iter().any(|e| e["type"] == "schedules_changed") {
            break;
        }
        let v = next_json(&mut ws).await;
        if v["type"] == "event" {
            seen.push(v["event"].clone());
        }
    }
    let cut = seen.iter().position(|e| e["type"] == "schedules_changed").unwrap();
    assert!(
        !seen[..cut].iter().any(|e| e["type"] == "reports_changed"),
        "报告没变不推：{:?}",
        seen.iter().map(|e| e["type"].clone()).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn schedules_list_and_run_now() {
    let schedules = r#"
- id: weekly
  description: 每周一写宏观周报
  cron: "0 9 * * 1"
  utc_offset: "+08:00"
  to: { role: macro }
  text: 写本周宏观周报
- id: routed
  cron: "*/5 * * * *"
  text: 看下 CPI
  enabled: false
"#;
    let rules = "rules: [{ id: 数据, when: { any: [CPI] }, to: { role: macro } }]";
    let turns = vec![
        ScriptedTurn::Text("周报写好了".into()),
        ScriptedTurn::Text("CPI 看完了".into()),
    ];
    let s = start_with_schedules(None, Some(rules), Some(schedules), turns).await;
    let mut ws = connect(s.addr, "").await.unwrap();

    let (r, _) = request(&mut ws, 1, json!({"type": "list_schedules"})).await;
    let list = r["data"].as_array().unwrap();
    assert_eq!(list.len(), 2, "{r}");
    let next = list[0]["next_run_ms"].as_i64().unwrap();
    assert!(next > ip_core::now_ms(), "{r}");
    // 北京时间周一 09:00 = UTC 周一 01:00。
    assert_eq!(next.div_euclid(60_000).rem_euclid(1440), 60, "{r}");
    assert_eq!((next.div_euclid(86_400_000) + 4).rem_euclid(7), 1, "{r}");
    assert!(list[1]["next_run_ms"].is_null(), "停用的没有下次运行时间：{r}");
    assert!(list[0]["last_run"].is_null());

    assert!(list[0].get("avg_duration_ms").is_none(), "没跑过不估用时：{r}");
    assert!(list[0].get("today_runs").is_none(), "{r}");

    // 立即运行：交给岗位里的员工，开一段新对话，署名定时任务。
    let (r, frames) = request(&mut ws, 2, json!({"type": "run_schedule", "schedule_id": "weekly"})).await;
    assert_eq!(r["data"]["agent_id"], "macro-1", "{r}");
    assert_eq!(r["data"]["message"]["author"]["name"], "定时任务·weekly", "{r}");
    let thread = r["data"]["message"]["thread_id"].clone();
    until_turn_finished(&mut ws, frames).await;

    // 不写 to 的按路由规则分派；停用的也能手动运行。
    let (r, _) = request(&mut ws, 3, json!({"type": "run_schedule", "schedule_id": "routed"})).await;
    assert_eq!(r["data"]["decision"]["by"], "rule", "{r}");
    assert_ne!(r["data"]["message"]["thread_id"], thread);

    let (r, _) = request(&mut ws, 4, json!({"type": "list_schedules"})).await;
    let last = &r["data"][0]["last_run"];
    assert_eq!(last["ok"], true, "{r}");
    assert_eq!(last["thread_id"], thread);
    // 用时按这段对话的轮次算（D-48）：跑完了，有用时，不再是运行中。
    assert!(last["duration_ms"].as_i64().is_some_and(|d| d >= 0), "{r}");
    assert!(last.get("running").is_none(), "{r}");
    assert_eq!(r["data"][0]["avg_duration_ms"], last["duration_ms"], "{r}");
    assert_eq!(r["data"][0]["today_runs"].as_array().unwrap().len(), 1, "{r}");
    let stored = s.app.runtime().store().setting("schedule.runs.weekly").await.unwrap();
    assert_eq!(stored.unwrap()[0]["thread_id"], thread);
    // 对话列表标出定时任务开的对话（D-54）。
    let (r, _) = request(&mut ws, 6, json!({"type": "list_threads"})).await;
    let listed = r["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["thread_id"] == thread)
        .cloned();
    assert_eq!(listed.unwrap()["kind"], "schedule", "{r}");

    let (r, _) = request(&mut ws, 5, json!({"type": "run_schedule", "schedule_id": "nope"})).await;
    assert_eq!(r["ok"], false);
}

/// 前几次调用返回 529（过载），之后照脚本回复。
struct Flaky {
    fail_first: std::sync::atomic::AtomicUsize,
    inner: ScriptedModel,
}

impl ip_models::ModelClient for Flaky {
    fn stream(&self, request: ip_models::ChatRequest) -> ip_models::EventStream {
        let left = self.fail_first.load(std::sync::atomic::Ordering::SeqCst);
        if left > 0 {
            self.fail_first.store(left - 1, std::sync::atomic::Ordering::SeqCst);
            let (tx, rx) = tokio::sync::mpsc::channel(1);
            tokio::spawn(async move {
                let _ = tx
                    .send(Err(ip_models::ModelError::Status {
                        status: 529,
                        body: "overloaded".into(),
                    }))
                    .await;
            });
            return rx;
        }
        self.inner.stream(request)
    }
}

/// 定时任务这一轮失败时重试（维护者 2026-12-02 定）：重试期间不通知；重试成功就算成功；
/// 重试次数用完还失败，把这次运行记成失败，只发一条“重试 N 次仍失败”的通知。
#[tokio::test]
async fn schedule_retries_then_notifies() {
    let schedules = r#"
- id: check
  cron: "0 8 * * *"
  to: { role: macro }
  text: 巡检
  retries: 2
"#;
    // 失败两次、第三次成功：重试 2 次正好救回来，不通知。
    let model = Arc::new(Flaky {
        fail_first: 2.into(),
        inner: ScriptedModel::new(vec![ScriptedTurn::Text("巡检正常".into())]),
    });
    let s = start_with_model(None, None, Some(schedules), model).await;
    s.app.notifier.start(s.app.runtime().clone());
    let mut alerts = s.app.notifier.subscribe();
    let spec = s.app.schedules().get("check").cloned().unwrap();
    assert_eq!(spec.retries, 2);
    let thread = ip_core::ThreadId::new();
    s.app.notifier.quiet(&thread);
    let events = s.app.runtime().subscribe();
    super::schedule::send_for_test(&s.app, &spec, thread.clone())
        .await
        .unwrap();
    super::schedule::watch_retries(
        s.app.clone(),
        "check".into(),
        "macro-1".into(),
        thread.clone(),
        2,
        false,
        Duration::from_millis(10),
        events,
    )
    .await;
    let messages = s
        .app
        .runtime()
        .store()
        .thread_messages(&thread, None, 100)
        .await
        .unwrap();
    assert!(
        messages
            .iter()
            .any(|m| matches!(&m.body, ip_core::Body::Text { text, .. } if text == "巡检正常")),
        "{messages:?}"
    );
    let failed_alert = |out: &crate::notify::Outgoing| matches!(out, crate::notify::Outgoing::Alert(a) if a.kind == crate::notify::AlertKind::Failed);
    while let Ok(out) = alerts.try_recv() {
        assert!(!failed_alert(&out), "重试期间和救回来以后都不该发失败通知：{out:?}");
    }

    // 一直失败：重试 2 次后通知一次，运行记录改成失败。
    let model = Arc::new(Flaky {
        fail_first: 100.into(),
        inner: ScriptedModel::new(vec![]),
    });
    let s = start_with_model(None, None, Some(schedules), model).await;
    s.app.notifier.start(s.app.runtime().clone());
    let mut alerts = s.app.notifier.subscribe();
    let thread = ip_core::ThreadId::new();
    s.app.notifier.quiet(&thread);
    let events = s.app.runtime().subscribe();
    let spec = s.app.schedules().get("check").cloned().unwrap();
    super::schedule::send_for_test(&s.app, &spec, thread.clone())
        .await
        .unwrap();
    super::schedule::record_for_test(&s.app, "check", &thread);
    super::schedule::watch_retries(
        s.app.clone(),
        "check".into(),
        "macro-1".into(),
        thread.clone(),
        2,
        false,
        Duration::from_millis(10),
        events,
    )
    .await;
    let mut got = Vec::new();
    while let Ok(out) = alerts.try_recv() {
        if failed_alert(&out) {
            got.push(out);
        }
    }
    assert_eq!(got.len(), 1, "只通知一次：{got:?}");
    let crate::notify::Outgoing::Alert(alert) = &*got[0] else {
        panic!("{got:?}")
    };
    assert_eq!(alert.title, "定时任务·check 重试 2 次仍失败");
    assert_eq!(alert.thread_id.as_ref(), Some(&thread));
    let runs = s
        .app
        .runtime()
        .store()
        .setting("schedule.runs.check")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(runs[0]["ok"], false, "{runs}");
    assert!(
        runs[0]["detail"].as_str().unwrap().starts_with("重试 2 次仍失败"),
        "{runs}"
    );
    // 三轮失败（第一次加两次重试）。
    let failed = s
        .app
        .runtime()
        .store()
        .thread_messages(&thread, None, 100)
        .await
        .unwrap()
        .iter()
        .filter(|m| m.notice == Some(ip_core::Notice::TurnFailed))
        .count();
    assert_eq!(failed, 3);
}

/// 不写 retries 默认重试 3 次，协议里不带；写了别的数照写；超过 10 拒绝。
#[test]
fn schedule_retries_default_and_limit() {
    let spec: crate::schedule::ScheduleSpec =
        serde_saphyr::from_str("{ id: a, cron: \"0 8 * * *\", text: x }").unwrap();
    assert_eq!(spec.retries, 3);
    assert!(serde_json::to_value(&spec).unwrap().get("retries").is_none());
    let spec: crate::schedule::ScheduleSpec =
        serde_saphyr::from_str("{ id: a, cron: \"0 8 * * *\", text: x, retries: 0 }").unwrap();
    assert_eq!(serde_json::to_value(&spec).unwrap()["retries"], 0);
    let org = OrgSpec { roles: vec![] };
    let mut bad = spec.clone();
    bad.retries = 11;
    assert!(matches!(
        crate::schedule::Schedules::new(vec![bad], &org, &[]),
        Err(crate::schedule::ScheduleError::Retries(..))
    ));
}

#[test]
fn schedules_are_validated() {
    let base = format!(
        "{EXAMPLE}schedules:\n  - {{ id: daily, cron: \"0 9 * * *\", utc_offset: \"+08:00\", to: {{ role: macro, agent: macro-1 }}, text: 早报 }}\n"
    );
    Config::from_yaml(&base).unwrap();
    for (from, to, why) in [
        ("0 9 * * *", "0 25 * * *", "小时超出范围"),
        ("\"+08:00\"", "\"8\"", "时区偏移格式"),
        ("role: macro, agent: macro-1", "role: nope", "岗位不存在"),
        ("agent: macro-1", "agent: macro-9", "员工不存在"),
        ("text: 早报", "text: \" \"", "消息为空"),
        ("id: daily", "id: \"a b\"", "id 不安全"),
    ] {
        let text = base.replacen(from, to, 1);
        assert!(Config::from_yaml(&text).is_err(), "{why} 应被拒绝");
    }
    let dup = format!("{base}  - {{ id: daily, cron: \"* * * * *\", text: x }}\n");
    assert!(Config::from_yaml(&dup).is_err(), "id 重复应被拒绝");
}

#[tokio::test]
async fn memory_background_task_distills_cooled_threads() {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let mut models = ModelRegistry::new();
    let model = Arc::new(ScriptedModel::new(vec![
        ScriptedTurn::Text("好的".into()),
        ScriptedTurn::Text("标题：小数位\n\n对方这次要求收益率写两位小数。".into()),
        ScriptedTurn::Text("## 怎么和这个团队配合\n某次对方要求收益率写两位小数。".into()),
    ]));
    models.insert("fake", model.clone());
    let role = Role {
        id: "macro".into(),
        name: None,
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
    // 闲置时间设成 0，对话一结束就算凉下来，测试不用等。
    let config = RuntimeConfig {
        memory: ip_runtime::memory::MemoryConfig {
            enabled: true,
            min_idle_hours: 0,
            ..Default::default()
        },
        ..RuntimeConfig::default()
    };
    let runtime = Runtime::new(store, models, config);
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
    let app = App::new(runtime, OrgSpec { roles: vec![role] }, None);
    let mut events = app.runtime().subscribe();
    let thread = ip_core::ThreadId::new();
    app.runtime()
        .send(
            &"macro-1".into(),
            thread.clone(),
            ip_core::Author::human("张三"),
            "收益率写两位小数",
        )
        .await
        .unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event, ip_runtime::RuntimeEvent::TurnFinished { .. }) {
            break;
        }
    }
    // 让“现在”晚于最后一条消息。
    tokio::time::sleep(Duration::from_millis(5)).await;

    app.start_memory();
    let saved = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(m) = app
                .runtime()
                .store()
                .thread_memory(&"macro".into(), &thread)
                .await
                .unwrap()
            {
                return m;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("后台任务应该在启动后马上跑一轮");
    assert_eq!(saved.slug.as_deref(), Some("小数位"));
    assert_eq!(saved.summary.as_deref(), Some("对方这次要求收益率写两位小数。"));
    // 同一轮里接着合并成岗位记忆摘要。
    let summary = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let got = ip_runtime::memory::get(
                app.runtime().store(),
                ip_runtime::memory::Layer::Summary,
                &"macro".into(),
            )
            .await
            .unwrap();
            if let Some(entry) = got {
                return entry.text;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("提炼之后应该接着合并");
    assert_eq!(summary, "## 怎么和这个团队配合\n某次对方要求收益率写两位小数。");
    assert_eq!(model.requests().len(), 3);
    app.close();
}

#[tokio::test]
async fn memory_page_requests_view_edit_forget_and_clear() {
    use ip_core::{RoleId, ThreadId};

    let server = start(None).await;
    let store = server.app.runtime().store();
    let role: RoleId = "macro".into();
    let thread: ThreadId = "t-decimals".into();
    store
        .put_thread_memory(ip_store::ThreadMemory {
            role_id: role.clone(),
            thread_id: thread.clone(),
            source_updated_ms: 10,
            generated_ms: 20,
            status: ip_store::MemoryStatus::Ok,
            slug: Some("小数位".into()),
            summary: Some("张三这次要求收益率写两位小数。".into()),
            attempts: 0,
            retry_after_ms: None,
        })
        .await
        .unwrap();
    let note_id = store
        .add_memory_note(&role, Some(&thread), "CPI 用同比", 30)
        .await
        .unwrap();
    let mut ws = connect(server.addr, "").await.unwrap();

    // 看：记忆默认开，页面要能看出来。
    let (reply, _) = request(&mut ws, 1, json!({"type": "get_memory", "role_id": "macro"})).await;
    assert_eq!(reply["ok"], true, "{reply}");
    let view = &reply["data"];
    assert_eq!(view["enabled"], true);
    assert_eq!(view["notes"], Value::Null);
    assert_eq!(view["threads"][0]["thread_id"], "t-decimals");
    assert_eq!(view["threads"][0]["title"], "小数位");
    assert_eq!(view["threads"][0]["usage_count"], 0);
    assert_eq!(view["corrections"][0]["note_id"], note_id);
    assert_eq!(view["corrections"][0]["applied_ms"], Value::Null);

    // 改决策者笔记和岗位记忆摘要。
    let (reply, _) = request(
        &mut ws,
        2,
        json!({"type": "save_memory_text", "role_id": "macro", "layer": "notes", "text": "报告用中文。"}),
    )
    .await;
    assert_eq!(reply["data"]["notes"]["text"], "报告用中文。", "{reply}");
    let (reply, _) = request(
        &mut ws,
        3,
        json!({"type": "save_memory_text", "role_id": "macro", "layer": "summary", "text": "## 干活的提示\n先取数。"}),
    )
    .await;
    assert_eq!(reply["data"]["summary"]["text"], "## 干活的提示\n先取数。", "{reply}");
    assert_eq!(reply["data"]["summary_from_threads"], 0);
    let (reply, _) = request(
        &mut ws,
        4,
        json!({"type": "save_memory_text", "role_id": "macro", "layer": "notes", "text": "长".repeat(20_001)}),
    )
    .await;
    assert_eq!(reply["ok"], false, "{reply}");

    // 删一条更正，抹掉一个对话的记忆。
    let (reply, _) = request(
        &mut ws,
        5,
        json!({"type": "delete_memory_note", "role_id": "macro", "note_id": note_id}),
    )
    .await;
    assert_eq!(reply["data"]["corrections"], json!([]), "{reply}");
    let (reply, _) = request(
        &mut ws,
        6,
        json!({"type": "forget_thread_memory", "role_id": "macro", "thread_id": "t-decimals"}),
    )
    .await;
    assert_eq!(reply["data"]["threads"], json!([]), "{reply}");

    // 按对话关记忆、再打开。
    let (reply, _) = request(
        &mut ws,
        7,
        json!({"type": "set_thread_memory", "thread_id": "t-private", "enabled": false}),
    )
    .await;
    assert_eq!(reply["data"], json!(["t-private"]), "{reply}");
    let (reply, _) = request(&mut ws, 8, json!({"type": "list_memory_off_threads"})).await;
    assert_eq!(reply["data"], json!(["t-private"]));
    let (reply, _) = request(
        &mut ws,
        9,
        json!({"type": "set_thread_memory", "thread_id": "t-private", "enabled": true}),
    )
    .await;
    assert_eq!(reply["data"], json!([]));

    // 清空：摘要没了，决策者笔记还在。
    let (reply, _) = request(&mut ws, 10, json!({"type": "clear_memory", "role_id": "macro"})).await;
    assert_eq!(reply["data"]["summary"], Value::Null, "{reply}");
    assert_eq!(reply["data"]["notes"]["text"], "报告用中文。");

    // 不认识的岗位一律拒绝，不会往设置表里写东西。
    for (id, body) in [
        (11, json!({"type": "get_memory", "role_id": "nobody"})),
        (
            12,
            json!({"type": "save_memory_text", "role_id": "nobody", "layer": "notes", "text": "x"}),
        ),
        (13, json!({"type": "clear_memory", "role_id": "nobody"})),
    ] {
        let (reply, _) = request(&mut ws, id, body).await;
        assert_eq!(reply["ok"], false, "{reply}");
    }
    assert!(store.setting("context.notes.nobody").await.unwrap().is_none());
    server.app.close();
}

/// 读到某种事件为止（中间的回复和别的事件跳过）。
async fn wait_event(ws: &mut Ws, kind: &str) -> Value {
    loop {
        let v = next_json(ws).await;
        if v["type"] == "event" && v["event"]["type"] == kind {
            return v["event"].clone();
        }
    }
}

/// 星图上人固定的轨道（D-40）：日常设备能改，整批校验，推给别的连接，重启后还在，删掉的员工不列。
#[tokio::test]
async fn orbit_pins_are_shared_validated_and_kept() {
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (token, _) = pair_device(&s, &mut admin, "李四的电脑").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();

    let (r, _) = request(&mut phone, 1, json!({"type": "list_orbit_pins"})).await;
    assert_eq!(r["data"], json!([]), "{r}");
    let (r, _) = request(
        &mut phone,
        2,
        json!({"type": "set_orbit_pins", "changes": [
            {"agent_id": "macro-1", "orbit_track": 2, "orbit_pinned_at": 1000},
            // 同一位员工出现两次以最后一次为准（拖进去又被挤出去）。
            {"agent_id": "macro-1", "orbit_track": 0, "orbit_pinned_at": 1700},
        ]}),
    )
    .await;
    let pinned = json!([{"agent_id": "macro-1", "orbit_track": 0, "orbit_pinned_at": 1700}]);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"], pinned);
    // 别的连接收到整张表。
    let event = wait_event(&mut admin, "orbit_pins_changed").await;
    assert_eq!(event["pins"], pinned);

    // 有一项不对就整批不改。
    for (n, changes) in [
        json!([{"agent_id": "nobody", "orbit_track": 1}]),
        json!([{"agent_id": "macro-1", "orbit_track": 1}, {"agent_id": "macro-1", "orbit_track": 3}]),
        json!([{"agent_id": "macro-1", "orbit_track": 1, "orbit_pinned_at": -1}]),
    ]
    .into_iter()
    .enumerate()
    {
        let (r, _) = request(
            &mut phone,
            10 + n as u64,
            json!({"type": "set_orbit_pins", "changes": changes}),
        )
        .await;
        assert_eq!(r["ok"], false, "{changes}: {r}");
    }
    let (r, _) = request(&mut admin, 20, json!({"type": "list_orbit_pins"})).await;
    assert_eq!(r["data"], pinned);

    // 重启后还在；员工从组织里删掉后不列，加回来时还在原来的轨道上。
    let reopen = |spawn: bool| {
        let dir = s._dir.path().join("ip.db");
        let org = (*s.app.org()).clone();
        let agents = s.app.runtime().agents();
        async move {
            let store = ip_store::testing::store_at(dir).await;
            let runtime = Runtime::new(store, ModelRegistry::new(), RuntimeConfig::default());
            if spawn {
                for agent in agents {
                    runtime
                        .spawn_agent(AgentSetup {
                            agent,
                            role: org.roles[0].clone(),
                            toolbox: None,
                            mcp: None,
                            data: None,
                            engine: None,
                        })
                        .unwrap();
                }
            }
            App::new(runtime, org, None)
        }
    };
    let without = reopen(false).await;
    assert!(crate::star_map::list(&without).await.unwrap().is_empty());
    let with = reopen(true).await;
    assert_eq!(
        serde_json::to_value(crate::star_map::list(&with).await.unwrap()).unwrap(),
        pinned
    );

    // 取消固定：orbit_track 为空。
    let (r, _) = request(
        &mut phone,
        30,
        json!({"type": "set_orbit_pins", "changes": [{"agent_id": "macro-1", "orbit_track": null}]}),
    )
    .await;
    assert_eq!(r["data"], json!([]), "{r}");
    let event = wait_event(&mut admin, "orbit_pins_changed").await;
    assert_eq!(event["pins"], json!([]));
}

/// 星球大小（人调的重要度，D-47）：日常设备能调，校验，推给别的连接，重启后还在；复位后不列。
/// 排队的样子日常设备也能看。
#[tokio::test]
async fn agent_importance_is_shared_validated_and_kept() {
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (token, _) = pair_device(&s, &mut admin, "李四的电脑").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();

    let (r, _) = request(&mut phone, 1, json!({"type": "list_agent_importance"})).await;
    assert_eq!(r["data"], json!([]), "{r}");
    let (r, _) = request(&mut phone, 2, json!({"type": "list_resource_contention"})).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"], json!([]), "端点没满时没人排队：{r}");

    let (r, _) = request(
        &mut phone,
        3,
        json!({"type": "set_agent_importance", "agent_id": "macro-1", "importance": 0.8, "updated_at_ms": 1700}),
    )
    .await;
    let set = json!([{"agent_id": "macro-1", "importance": 0.8, "updated_at_ms": 1700}]);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"], set);
    let event = wait_event(&mut admin, "agent_importance_changed").await;
    assert_eq!(event["importance"], set);

    // 不对的不改。
    for (n, body) in [
        json!({"type": "set_agent_importance", "agent_id": "nobody", "importance": 0.5}),
        json!({"type": "set_agent_importance", "agent_id": "macro-1", "importance": 1.5}),
        json!({"type": "set_agent_importance", "agent_id": "macro-1", "importance": -0.1}),
        json!({"type": "set_agent_importance", "agent_id": "macro-1", "importance": 0.3, "updated_at_ms": -1}),
        json!({"type": "clear_agent_importance", "agent_id": "nobody"}),
    ]
    .into_iter()
    .enumerate()
    {
        let (r, _) = request(&mut phone, 10 + n as u64, body.clone()).await;
        assert_eq!(r["ok"], false, "{body}: {r}");
    }
    let (r, _) = request(&mut admin, 20, json!({"type": "list_agent_importance"})).await;
    assert_eq!(r["data"], set);

    // 没给时间用主机收到的时间。
    let (r, _) = request(
        &mut phone,
        21,
        json!({"type": "set_agent_importance", "agent_id": "macro-1", "importance": 0.25}),
    )
    .await;
    assert_eq!(r["data"][0]["importance"], 0.25, "{r}");
    assert!(r["data"][0]["updated_at_ms"].as_i64().unwrap() > 1700, "{r}");
    let kept = r["data"].clone();
    let event = wait_event(&mut admin, "agent_importance_changed").await;
    assert_eq!(event["importance"], kept);

    // 重启后还在；员工从组织里删掉后不列。
    let reopen = |spawn: bool| {
        let dir = s._dir.path().join("ip.db");
        let org = (*s.app.org()).clone();
        let agents = s.app.runtime().agents();
        async move {
            let store = ip_store::testing::store_at(dir).await;
            let runtime = Runtime::new(store, ModelRegistry::new(), RuntimeConfig::default());
            if spawn {
                for agent in agents {
                    runtime
                        .spawn_agent(AgentSetup {
                            agent,
                            role: org.roles[0].clone(),
                            toolbox: None,
                            mcp: None,
                            data: None,
                            engine: None,
                        })
                        .unwrap();
                }
            }
            App::new(runtime, org, None)
        }
    };
    let without = reopen(false).await;
    assert!(crate::star_map::list_importance(&without).await.unwrap().is_empty());
    let with = reopen(true).await;
    crate::star_map::load_importance(&with).await;
    assert_eq!(
        serde_json::to_value(crate::star_map::list_importance(&with).await.unwrap()).unwrap(),
        kept
    );

    // 复位：回到没调过。
    let (r, _) = request(
        &mut phone,
        30,
        json!({"type": "clear_agent_importance", "agent_id": "macro-1"}),
    )
    .await;
    assert_eq!(r["data"], json!([]), "{r}");
    let event = wait_event(&mut admin, "agent_importance_changed").await;
    assert_eq!(event["importance"], json!([]));
}

/// 附件（D-51）：日常设备能上传、看、随消息发；主机按内容认类型、去掉路径；不合规的不存、不发。
#[tokio::test]
async fn attachments_upload_read_and_ride_along_with_messages() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (token, _) = pair_device(&s, &mut admin, "李四的电脑").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();

    let png = b"\x89PNG\r\n\x1a\nfake-image-bytes".to_vec();
    let (r, _) = request(
        &mut phone,
        1,
        json!({"type": "upload_attachment", "name": "../../下载/图.txt", "data_base64": b64.encode(&png)}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    let image = r["data"].clone();
    assert_eq!(image["name"], "图.txt", "去掉路径");
    assert_eq!(image["mime"], "image/png", "按内容认，不看扩展名");
    assert_eq!(image["bytes"], png.len());
    let (r, _) = request(
        &mut phone,
        2,
        json!({"type": "upload_attachment", "name": "要点.md", "data_base64": b64.encode("# 要点")}),
    )
    .await;
    let doc = r["data"].clone();
    assert_eq!(doc["mime"], "text/markdown", "{r}");

    // 读回来一样。
    let (r, _) = request(
        &mut phone,
        3,
        json!({"type": "read_attachment", "attachment_id": image["id"]}),
    )
    .await;
    assert_eq!(r["data"]["attachment"], image, "{r}");
    assert_eq!(b64.decode(r["data"]["data_base64"].as_str().unwrap()).unwrap(), png);

    // 不合规的不存。
    let too_big = "A".repeat(crate::attachments::MAX_BYTES / 3 * 4 + 16);
    for (n, (data, why)) in [
        ("不是 base64!".to_string(), "base64"),
        (String::new(), "空"),
        (too_big, "太大"),
    ]
    .into_iter()
    .enumerate()
    {
        let (r, _) = request(
            &mut phone,
            10 + n as u64,
            json!({"type": "upload_attachment", "name": "x", "data_base64": data}),
        )
        .await;
        assert_eq!(r["ok"], false, "{why}: {r}");
        assert!(r["error"].as_str().unwrap().contains(why), "{why}: {r}");
    }
    let (r, _) = request(
        &mut phone,
        20,
        json!({"type": "read_attachment", "attachment_id": "nope"}),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");

    // 随消息发：只带附件、不写字也行；消息里记着附件的说明。
    let (r, _) = request(
        &mut phone,
        30,
        json!({"type": "send", "agent_id": "macro-1", "text": "", "attachments": [image["id"], doc["id"], image["id"]]}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        r["data"]["message"]["body"]["attachments"],
        json!([image, doc]),
        "重复的只算一次：{r}"
    );
    assert_eq!(r["data"]["message"]["author"]["name"], "李四的电脑");

    // 找不到的、太多的、空消息：不发。
    let nine: Vec<Value> = (0..9).map(|i| json!(format!("a{i}"))).collect();
    for (n, (body, why)) in [
        (
            json!({"type": "send", "agent_id": "macro-1", "text": "看", "attachments": ["nope"]}),
            "找不到附件",
        ),
        (
            json!({"type": "send", "agent_id": "macro-1", "text": "看", "attachments": nine}),
            "最多带 8 个",
        ),
        (
            json!({"type": "send", "agent_id": "macro-1", "text": " ", "attachments": []}),
            "不能为空",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (r, _) = request(&mut phone, 40 + n as u64, body).await;
        assert_eq!(r["ok"], false, "{why}: {r}");
        assert!(r["error"].as_str().unwrap().contains(why), "{why}: {r}");
    }
}

/// 删除附件（D-61）：只有管理设备能删；删了以后推 `attachment_deleted`，读不到内容、不能再发，消息里的说明还在。
#[tokio::test]
async fn admins_delete_attachments_and_everyone_hears_about_it() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (token, _) = pair_device(&s, &mut admin, "李四的电脑").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();
    let (r, _) = request(
        &mut phone,
        1,
        json!({"type": "upload_attachment", "name": "要点.md", "data_base64": b64.encode("# 要点")}),
    )
    .await;
    let doc = r["data"].clone();
    let (r, _) = request(
        &mut phone,
        2,
        json!({"type": "send", "agent_id": "macro-1", "text": "看", "attachments": [doc["id"]]}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    let thread = r["data"]["message"]["thread_id"].clone();

    // 日常设备删不了。
    let (r, _) = request(
        &mut phone,
        3,
        json!({"type": "delete_attachment", "attachment_id": doc["id"]}),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("管理"), "{r}");

    // 管理设备删：回附件的说明，所有人收到事件。
    let (r, _) = request(
        &mut admin,
        100,
        json!({"type": "delete_attachment", "attachment_id": doc["id"]}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["data"]["attachment"], doc);
    assert_eq!(r["data"]["workspace_copies"], 0, "测试里的员工没有工作目录");
    let event = wait_event(&mut phone, "attachment_deleted").await;
    assert_eq!(event["attachment_id"], doc["id"]);

    // 读不到内容，也不能再发；对话里那条消息的说明还在。
    let (r, _) = request(
        &mut phone,
        4,
        json!({"type": "read_attachment", "attachment_id": doc["id"]}),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("已删除"), "{r}");
    let (r, _) = request(
        &mut phone,
        5,
        json!({"type": "send", "agent_id": "macro-1", "text": "再看", "attachments": [doc["id"]]}),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("已删除，不能再发"), "{r}");
    let (r, _) = request(&mut phone, 6, json!({"type": "history", "thread_id": thread})).await;
    let first = r["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["author"]["kind"] == "human")
        .unwrap();
    assert_eq!(first["body"]["attachments"], json!([doc]));

    // 删过的再删照样成功；没有的报找不到。
    let (r, _) = request(
        &mut admin,
        101,
        json!({"type": "delete_attachment", "attachment_id": doc["id"]}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    let (r, _) = request(
        &mut admin,
        102,
        json!({"type": "delete_attachment", "attachment_id": "nope"}),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("找不到附件"), "{r}");
}

/// PDF、Word 上传时转成文字存下（D-56）：日常设备从 App 上传，主机认出类型、转文字；转不出字的照样存。
#[tokio::test]
async fn uploaded_pdf_and_docx_are_stored_with_their_text() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let fixture = |name: &str| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name),
        )
        .unwrap()
    };
    let s = start(Some("s3cret")).await;
    let mut admin = connect(s.addr, "?token=s3cret").await.unwrap();
    let (token, _) = pair_device(&s, &mut admin, "李四的电脑").await;
    let mut phone = connect(s.addr, &format!("?token={token}")).await.unwrap();
    let mut ids = Vec::new();
    for (n, (name, data, mime)) in [
        ("季报.pdf", fixture("zh-embedded-font.pdf"), ip_core::MIME_PDF),
        // 扩展名不对也按内容认。
        ("纪要.bin", fixture("zh.docx"), ip_core::MIME_DOCX),
        ("坏的.pdf", b"%PDF-1.7 broken".to_vec(), ip_core::MIME_PDF),
    ]
    .into_iter()
    .enumerate()
    {
        let (r, _) = request(
            &mut phone,
            n as u64 + 1,
            json!({"type": "upload_attachment", "name": name, "data_base64": b64.encode(&data)}),
        )
        .await;
        assert_eq!(r["ok"], true, "{name}: {r}");
        assert_eq!(r["data"]["mime"], mime, "{name}: {r}");
        assert!(r["data"].get("text").is_none(), "回复里不带文字：{r}");
        ids.push(ip_core::AttachmentId::from(r["data"]["id"].as_str().unwrap()));
    }
    let texts = s.app.runtime().store().attachment_texts(&ids).await.unwrap();
    assert_eq!(
        texts[&ids[0]],
        "本月居民消费价格同比上涨百分之零点三。\nCore inflation 核心通胀 2.9%"
    );
    assert!(texts[&ids[1]].starts_with("季度报告\n"), "{texts:?}");
    assert!(!texts.contains_key(&ids[2]), "转不出字的照样存，只是没有文字");
    // 原文件照旧读得回来。
    let (r, _) = request(
        &mut phone,
        10,
        json!({"type": "read_attachment", "attachment_id": ids[2]}),
    )
    .await;
    assert_eq!(
        b64.decode(r["data"]["data_base64"].as_str().unwrap()).unwrap(),
        b"%PDF-1.7 broken"
    );
}

/// 进度表（D-43）：员工跑完一轮后记在主机上，`list_progress` 回每位员工的状态和要人看的时间点。
#[tokio::test]
async fn progress_board_lists_every_agent() {
    let s = start(Some("s3cret")).await;
    let mut ws = connect(s.addr, "?token=s3cret").await.unwrap();
    let (r, _) = request(&mut ws, 1, json!({"type": "list_progress"})).await;
    assert_eq!(r["ok"], true, "{r}");
    let agents = r["data"]["agents"].as_array().unwrap();
    assert!(!agents.is_empty());
    assert!(
        agents.iter().all(|a| a["phase"] == "idle" && a["headline"].is_null()),
        "{r}"
    );
    assert_eq!(r["data"]["attention"], json!([]));

    let (r, _) = request(
        &mut ws,
        2,
        json!({"type": "send", "agent_id": "macro-1", "text": "CPI 怎么样"}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    wait_event(&mut ws, "turn_finished").await;
    let (r, _) = request(&mut ws, 3, json!({"type": "list_progress"})).await;
    let me = r["data"]["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["agent_id"] == "macro-1")
        .unwrap()
        .clone();
    assert_eq!(me["phase"], "idle", "{r}");
    assert!(r["data"]["now_ms"].as_i64().unwrap() > 0);
    let turns = s
        .app
        .runtime
        .store()
        .recent_turns(&"macro".into(), false, 10)
        .await
        .unwrap();
    assert_eq!(turns.len(), 1, "这一轮记在主机上");
}

/// 等一个满足 `pred` 的事件：先看请求途中已经收到的 `seen`，没有再接着读。
async fn wait_for(ws: &mut Ws, seen: &[Value], pred: impl Fn(&Value) -> bool) -> Value {
    if let Some(v) = seen.iter().find(|v| v["type"] == "event" && pred(&v["event"])) {
        return v["event"].clone();
    }
    loop {
        let v = next_json(ws).await;
        if v["type"] == "event" && pred(&v["event"]) {
            return v["event"].clone();
        }
    }
}

/// 要验收的任务（D-41）经 `/ws`：建任务时勾上；员工交回后推验收卡片；打回带意见写进负责人的对话；
/// 任务页把等验收的任务改成 done 等于在卡片上选通过，通过后解除这位员工的轨道固定；别的改法被拒。
#[tokio::test]
async fn reviewed_tasks_over_websocket() {
    let s = start_scripted(
        None,
        None,
        vec![
            ScriptedTurn::Text("收到，在写".into()),
            ScriptedTurn::Text("补上了 PPI".into()),
        ],
    )
    .await;
    let mut ws = connect(s.addr, "").await.unwrap();
    let (r, seen) = request(
        &mut ws,
        1,
        json!({"type": "create_task", "title": "写 CPI 点评", "assignee": "macro-1", "needs_approval": true, "author": "张三"}),
    )
    .await;
    assert_eq!(r["data"]["needs_approval"], true, "{r}");
    let task_id: ip_core::TaskId = r["data"]["id"].as_str().unwrap().into();
    let work_thread = r["data"]["thread_id"].as_str().unwrap().to_string();
    wait_for(&mut ws, &seen, |e| e["type"] == "turn_finished").await;
    let (r, _) = request(
        &mut ws,
        2,
        json!({"type": "set_orbit_pins", "changes": [{"agent_id": "macro-1", "orbit_track": 0}]}),
    )
    .await;
    assert_eq!(r["data"][0]["orbit_track"], 0, "{r}");

    // 员工交回（真实运行里由它调用 update_task 工具）。
    let w1 = ip_core::Author::Agent {
        agent_id: "macro-1".into(),
    };
    let submit = |result: &str| ip_runtime::TaskUpdate {
        status: Some(ip_core::TaskStatus::Done),
        result: Some(result.into()),
        ..Default::default()
    };
    s.app
        .runtime()
        .update_task(&task_id, submit("初稿"), &w1)
        .await
        .unwrap();
    let pending_card = |e: &Value| e["type"] == "approval_changed" && e["approval"]["state"]["state"] == "pending";
    let card = wait_for(&mut ws, &[], pending_card).await["approval"].clone();
    assert_eq!(card["subject"]["kind"], "task_completion", "{card}");
    assert_eq!(card["subject"]["agent_id"], "macro-1");
    assert_eq!(card["subject"]["thread_id"], work_thread.as_str());
    assert_eq!(card["reason"], "初稿");

    // 等验收时任务页取消不了。
    let (r, _) = request(
        &mut ws,
        3,
        json!({"type": "update_task", "task_id": task_id.as_str(), "status": "cancelled"}),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");

    // 打回，带上要改的。
    let (r, seen) = request(
        &mut ws,
        4,
        json!({"type": "resolve_approval", "approval_id": card["id"], "choice": 1, "note": "加上 PPI", "author": "张三"}),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    wait_for(&mut ws, &seen, |e| e["type"] == "turn_finished").await;
    let (h, _) = request(&mut ws, 5, json!({"type": "history", "thread_id": work_thread})).await;
    let texts: Vec<&str> = h["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["body"]["text"].as_str())
        .collect();
    assert!(
        texts
            .iter()
            .any(|t| t.contains("张三 验收没通过") && t.contains("要改的：加上 PPI")),
        "{texts:?}"
    );
    assert_eq!(texts.last(), Some(&"补上了 PPI"), "打回后负责人被叫回来接着改");
    let (t, _) = request(&mut ws, 6, json!({"type": "list_tasks"})).await;
    assert_eq!(t["data"][0]["status"], "in_progress");
    let (p, _) = request(&mut ws, 7, json!({"type": "list_orbit_pins"})).await;
    assert_eq!(p["data"].as_array().unwrap().len(), 1, "打回不解除轨道固定");

    // 再交回；任务页改成 done 等于在新卡片上选通过。
    s.app
        .runtime()
        .update_task(&task_id, submit("初稿 + PPI"), &w1)
        .await
        .unwrap();
    let second =
        wait_for(&mut ws, &[], |e| pending_card(e) && e["approval"]["id"] != card["id"]).await["approval"].clone();
    let (r, seen) = request(
        &mut ws,
        8,
        json!({"type": "update_task", "task_id": task_id.as_str(), "status": "done", "author": "李四"}),
    )
    .await;
    assert_eq!(r["data"]["status"], "done", "{r}");
    wait_for(&mut ws, &seen, |e| {
        e["type"] == "orbit_pins_changed" && e["pins"] == json!([])
    })
    .await;
    let (p, _) = request(&mut ws, 11, json!({"type": "list_orbit_pins"})).await;
    assert_eq!(p["data"], json!([]), "通过后解除轨道固定");
    let (a, _) = request(&mut ws, 9, json!({"type": "list_approvals"})).await;
    let resolved = a["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == second["id"])
        .unwrap()
        .clone();
    assert_eq!(resolved["state"]["state"], "resolved", "{resolved}");
    assert_eq!(resolved["state"]["choice"], 0);
    assert_eq!(resolved["state"]["by"], "李四");
    let (a, _) = request(&mut ws, 10, json!({"type": "list_approvals", "pending_only": true})).await;
    assert_eq!(a["data"], json!([]));
}

/// 在线改组织（D-42）：新建岗位和员工、改形态和名字、删 ip.yaml 里的员工，存进数据库、重启后还在；
/// 和 ip.yaml 一样整份校验，不过就什么都不动。
#[tokio::test]
async fn org_can_be_changed_online_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    let text = EXAMPLE.replace("api_key_env: DEEPSEEK_API_KEY, ", "")
        + "schedules:\n  - { id: daily, cron: \"0 9 * * *\", to: { role: macro, agent: macro-2 }, text: 早报 }\n";
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    let mut ws = connect(addr, "").await.unwrap();
    let mut n = 0;
    let mut call = async |ws: &mut Ws, body: Value| {
        n += 1;
        request(ws, n, body).await
    };

    // 新建岗位：和 ip.yaml 一样校验。
    let writer = json!({"id": "writer", "name": "撰稿", "description": "写评论文章", "model": {"default": "deepseek/deepseek-chat"}});
    let (r, seen) = call(&mut ws, json!({"type": "create_role", "role": writer})).await;
    assert_eq!(r["data"]["name"], "撰稿", "{r}");
    let changed = wait_for(&mut ws, &seen, |e| e["type"] == "org_changed").await;
    assert_eq!(changed["roles"].as_array().unwrap().len(), 2);
    for (role, why) in [
        (
            json!({"id": "macro", "description": "x", "model": {"default": "deepseek/m"}}),
            "已经有了",
        ),
        (
            json!({"id": "x1", "description": "x", "model": {"default": "nope/m"}}),
            "端点",
        ),
        (
            json!({"id": "a b", "description": "x", "model": {"default": "deepseek/m"}}),
            "只能包含",
        ),
        (
            json!({"id": "x2", "description": "x", "model": {"default": "deepseek/m"}, "budget_per_day_usd": 1}),
            "价格",
        ),
    ] {
        let (r, _) = call(&mut ws, json!({"type": "create_role", "role": role})).await;
        assert_eq!(r["ok"], false, "{why}: {r}");
        assert!(r["error"].as_str().unwrap().contains(why), "{why}: {r}");
    }

    // 新建员工：用默认工作目录，带星图形态。
    let (r, seen) = call(
        &mut ws,
        json!({"type": "create_agent", "agent_id": "w-1", "role": "writer", "name": "小撰", "celestial_style": "saturn"}),
    )
    .await;
    assert_eq!(r["data"]["celestial_style"], "saturn", "{r}");
    wait_for(&mut ws, &seen, |e| {
        e["type"] == "org_changed" && e["agents"].as_array().unwrap().iter().any(|a| a["id"] == "w-1")
    })
    .await;
    assert!(dir.path().join("data/workspaces/w-1").is_dir());
    for (body, why) in [
        (
            json!({"type": "create_agent", "agent_id": "macro-1", "role": "macro", "name": "重名"}),
            "已经有了",
        ),
        (
            json!({"type": "create_agent", "agent_id": "w-2", "role": "nobody", "name": "x"}),
            "不存在",
        ),
        (
            json!({"type": "create_agent", "agent_id": "w-2", "role": "writer", "name": "x", "celestial_style": "sun"}),
            "celestial_style",
        ),
        (
            json!({"type": "create_agent", "agent_id": "w-2", "role": "writer", "name": " "}),
            "名字",
        ),
    ] {
        let (r, _) = call(&mut ws, body.clone()).await;
        assert_eq!(r["ok"], false, "{body}: {r}");
        assert!(r["error"].as_str().unwrap().contains(why), "{body}: {r}");
    }

    // 改：清掉形态（不用重启），改名字（重启他）。
    let (r, _) = call(
        &mut ws,
        json!({"type": "update_agent", "agent_id": "w-1", "celestial_style": ""}),
    )
    .await;
    assert!(r["data"].get("celestial_style").is_none(), "{r}");
    let (r, _) = call(
        &mut ws,
        json!({"type": "update_agent", "agent_id": "w-1", "name": "小撰二"}),
    )
    .await;
    assert_eq!(r["data"]["name"], "小撰二", "{r}");

    // 删：定时任务还指着的不能删；ip.yaml 里的也能删。
    let (r, _) = call(&mut ws, json!({"type": "delete_agent", "agent_id": "macro-2"})).await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("macro-2"), "{r}");
    let (r, _) = call(&mut ws, json!({"type": "delete_agent", "agent_id": "macro-1"})).await;
    assert_eq!(r["ok"], true, "{r}");
    let (r, _) = call(&mut ws, json!({"type": "list_agents"})).await;
    let ids: Vec<&str> = r["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["macro-2", "w-1"]);
    let (r, _) = call(&mut ws, json!({"type": "send", "agent_id": "macro-1", "text": "在吗"})).await;
    assert_eq!(r["ok"], false, "删掉的员工收不到消息：{r}");
    drop(ws);
    app.shutdown().await;

    // 重启：照旧用这些改动。
    let app = App::from_config(&c).await.unwrap();
    let agents = app.runtime().agents();
    let names: Vec<(&str, &str)> = agents.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
    assert_eq!(names, [("macro-2", "小观"), ("w-1", "小撰二")]);
    assert!(app.org().role(&"writer".into()).is_some());

    // ip.yaml 改得和存下的改动对不上（存下的岗位用的端点没了）：只用 ip.yaml，照常启动。
    let mut renamed = c.clone();
    renamed.endpoints.clear();
    renamed.endpoints.insert(
        "other".into(),
        serde_saphyr::from_str("{ base_url: \"http://127.0.0.1:9/v1\" }").unwrap(),
    );
    for r in &mut renamed.roles {
        r.model.default = "other/m".into();
    }
    app.shutdown().await;
    let app = App::from_config(&renamed).await.unwrap();
    let ids: Vec<String> = app.runtime().agents().iter().map(|a| a.id.to_string()).collect();
    assert_eq!(ids, ["macro-1", "macro-2"], "存下的岗位用的端点没了：这次只用 ip.yaml");
}

/// 在线改岗位、删岗位（D-44）：整个替换、和 ip.yaml 一样整份校验；还有员工的岗位删不掉；重启后还在。
#[tokio::test]
async fn roles_can_be_updated_and_deleted_online() {
    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    let text = EXAMPLE.replace("api_key_env: DEEPSEEK_API_KEY, ", "").replacen(
        "agents:",
        "  - id: spare\n    description: 备用岗位\n    model: { default: deepseek/deepseek-chat }\nagents:",
        1,
    );
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    let mut ws = connect(addr, "").await.unwrap();
    let mut n = 0;
    let mut call = async |ws: &mut Ws, body: Value| {
        n += 1;
        request(ws, n, body).await
    };

    // 改 ip.yaml 里的岗位：整个替换，员工都还在（重启过）。
    let macro_role = json!({
        "id": "macro", "name": "宏观研究", "squad_name": "宏观研究组", "description": "撰写宏观研报和数据点评。",
        "model": {"default": "deepseek/deepseek-reasoner", "escalate": "deepseek/deepseek-chat"},
        "approve_completion": true,
    });
    let (r, seen) = call(&mut ws, json!({"type": "update_role", "role": macro_role})).await;
    assert_eq!(r["data"]["model"]["default"], "deepseek/deepseek-reasoner", "{r}");
    assert_eq!(r["data"]["approve_completion"], true);
    // 小组名（D-60）跟着岗位存、跟着岗位下发。
    assert_eq!(r["data"]["squad_name"], "宏观研究组");
    wait_for(&mut ws, &seen, |e| {
        e["type"] == "org_changed" && e["roles"].as_array().unwrap().iter().any(|x| x["name"] == "宏观研究")
    })
    .await;
    let ids: Vec<String> = app.runtime().agents().iter().map(|a| a.id.to_string()).collect();
    assert_eq!(ids, ["macro-1", "macro-2"]);
    // 校验和 ip.yaml 一样；不过就不动。
    for (role, why) in [
        (
            json!({"id": "macro", "description": "x", "model": {"default": "nope/m"}}),
            "端点",
        ),
        (
            json!({"id": "nobody", "description": "x", "model": {"default": "deepseek/m"}}),
            "找不到岗位",
        ),
        (
            json!({"id": "macro", "description": " ", "model": {"default": "deepseek/m"}}),
            "description",
        ),
        (
            json!({"id": "macro", "squad_name": " ", "description": "x", "model": {"default": "deepseek/m"}}),
            "squad_name",
        ),
    ] {
        let (r, _) = call(&mut ws, json!({"type": "update_role", "role": role})).await;
        assert_eq!(r["ok"], false, "{why}: {r}");
        assert!(r["error"].as_str().unwrap().contains(why), "{why}: {r}");
    }
    assert_eq!(app.org().role(&"macro".into()).unwrap().display_name(), "宏观研究");

    // 删岗位：还有员工的删不掉；没员工的能删，删掉后不能再往它派活。
    let (r, _) = call(&mut ws, json!({"type": "delete_role", "role_id": "macro"})).await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap().contains("macro-1"), "{r}");
    let (r, _) = call(&mut ws, json!({"type": "delete_role", "role_id": "spare"})).await;
    assert_eq!(r["ok"], true, "{r}");
    let (r, _) = call(&mut ws, json!({"type": "list_roles"})).await;
    let roles: Vec<&str> = r["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["macro"]);
    let (r, _) = call(&mut ws, json!({"type": "create_task", "title": "x", "role": "spare"})).await;
    assert_eq!(r["ok"], false, "删掉的岗位不能再派活：{r}");
    drop(ws);
    app.shutdown().await;

    // 重启后照旧。
    let app = App::from_config(&c).await.unwrap();
    let org = app.org();
    assert!(org.role(&"spare".into()).is_none());
    let macro_role = org.role(&"macro".into()).unwrap();
    assert_eq!(macro_role.model.default, "deepseek/deepseek-reasoner");
    assert!(macro_role.approve_completion);
    app.shutdown().await;
}

/// ip.yaml 里的小兵（D-50）：只有两层、和组长同岗位、协调员不带小兵、小兵的几项只有小兵能写、换的模型要有端点。
#[test]
fn sub_agents_in_ip_yaml_are_validated() {
    let ok = EXAMPLE.to_string()
        + "  - { id: s-1, role: macro, name: 核对兵, lead: macro-1, specialty: 只核对口径, charm_style: comet, charm_tone: gold, model: deepseek/deepseek-reasoner }\n";
    let c = Config::from_yaml(&ok).unwrap();
    c.validate().unwrap();
    let a = c.agents[2].agent();
    assert_eq!(a.lead.as_ref().map(|l| l.as_str()), Some("macro-1"));
    assert_eq!(a.model.as_deref(), Some("deepseek/deepseek-reasoner"));
    let coordinator = EXAMPLE.replacen(
        "agents:",
        "  - id: coord\n    description: 协调\n    coordinator: true\n    model: { default: deepseek/deepseek-chat }\nagents:\n  - { id: c-1, role: coord, name: 协调员 }",
        1,
    );
    for (yaml, why) in [
        (
            EXAMPLE.to_string() + "  - { id: s-1, role: macro, name: x, lead: nobody }\n",
            "不存在",
        ),
        (
            EXAMPLE.to_string()
                + "  - { id: s-1, role: macro, name: x, lead: macro-1 }\n  - { id: s-2, role: macro, name: y, lead: s-1 }\n",
            "只有两层",
        ),
        (
            coordinator.clone() + "  - { id: s-1, role: coord, name: x, lead: c-1 }\n",
            "协调员不带小兵",
        ),
        (
            coordinator + "  - { id: s-1, role: macro, name: x, lead: c-1 }\n",
            "岗位要和组长",
        ),
        (
            EXAMPLE.to_string() + "  - { id: s-1, role: macro, name: x, specialty: 核对 }\n",
            "不能写 specialty",
        ),
        (
            EXAMPLE.to_string() + "  - { id: s-1, role: macro, name: x, lead: macro-1, charm_style: mars }\n",
            "charm_style",
        ),
        (
            EXAMPLE.to_string() + "  - { id: s-1, role: macro, name: x, lead: macro-1, charm_tone: red }\n",
            "charm_tone",
        ),
        (
            EXAMPLE.to_string() + "  - { id: s-1, role: macro, name: x, lead: macro-1, model: nope/m }\n",
            "端点",
        ),
    ] {
        let err = Config::from_yaml(&yaml).and_then(|c| c.validate().map(|_| c));
        let err = err.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains(why), "{why}: {err}");
    }
}

/// 岗位开临时小兵的校验（D-59）：协调员不能开，上限 1 到 10。
#[test]
fn spawn_sub_agents_on_roles_are_validated() {
    let with = |extra: &str| {
        EXAMPLE.replacen(
            "agents:",
            &format!("  - id: lead\n    description: 组长岗位\n    model: {{ default: deepseek/deepseek-chat }}\n{extra}agents:"),
            1,
        )
    };
    let ok = Config::from_yaml(&with("    spawn_sub_agents: true\n    max_sub_agents: 2\n")).unwrap();
    ok.validate().unwrap();
    let role = ok.org().roles.into_iter().find(|r| r.id.as_str() == "lead").unwrap();
    assert!(role.spawn_sub_agents);
    assert_eq!(role.sub_agent_limit(), 2);
    for (extra, why) in [
        ("    coordinator: true\n    spawn_sub_agents: true\n", "协调员不带小兵"),
        ("    max_sub_agents: 0\n", "1 到 10"),
        ("    max_sub_agents: 11\n", "1 到 10"),
    ] {
        let err = Config::from_yaml(&with(extra)).and_then(|c| c.validate().map(|_| c));
        let err = err.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains(why), "{why}: {err}");
    }
}

/// 组长派的临时小兵（D-59）走在线改组织：建在组长麾下（临时、存数据库、推 org_changed），收起时删掉；常驻的不自动收。
#[tokio::test]
async fn temporary_sub_agents_go_through_online_org_changes() {
    use ip_runtime::sub_agents::{SpawnRequest, SubAgentHost as _};

    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    let text = EXAMPLE.replace("api_key_env: DEEPSEEK_API_KEY, ", "");
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    let host = crate::org_admin::SubAgentHost(app.clone());
    let mut events = app.runtime.subscribe();

    let sub = host
        .spawn(SpawnRequest {
            lead: "macro-1".into(),
            role: "macro".into(),
            name: "CPI 核对兵".into(),
            specialty: "只核对 CPI 口径".into(),
        })
        .await
        .unwrap();
    assert!(sub.id.as_str().starts_with("macro-1-tmp-"), "{}", sub.id);
    assert_eq!(sub.lead.as_ref().map(|l| l.as_str()), Some("macro-1"));
    assert!(!sub.lifecycle.is_persistent());
    assert_eq!(sub.specialty.as_deref(), Some("只核对 CPI 口径"));
    assert!(ip_core::CHARM_STYLES.contains(&sub.charm_style.as_deref().unwrap()));
    let lead = app
        .runtime
        .agents()
        .into_iter()
        .find(|a| a.id.as_str() == "macro-1")
        .unwrap();
    assert_eq!(sub.tools_enabled, lead.tools_enabled, "工具开关跟组长");
    let workspaces = app.workspaces();
    assert_eq!(
        workspaces.get(&sub.id),
        workspaces.get(&lead.id),
        "和组长用同一个工作目录，组长读得到他写的报告"
    );
    assert!(workspaces.get(&sub.id).is_some());
    let changed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(ip_runtime::RuntimeEvent::OrgChanged { agents, .. }) = events.recv().await
                && agents.iter().any(|a| a.id == sub.id)
            {
                return;
            }
        }
    })
    .await;
    assert!(changed.is_ok(), "要推 org_changed");
    let saved = crate::org_admin::load(app.runtime.store()).await;
    assert!(
        saved.agents.iter().any(|a| a.id == sub.id.as_str()),
        "存进数据库，重启后还在"
    );

    // 常驻的不自动收起。
    let err = host.retire("macro-1".into()).await.unwrap_err();
    assert!(err.contains("不是临时小兵"), "{err}");

    host.retire(sub.id.clone()).await.unwrap();
    assert!(app.runtime.agents().iter().all(|a| a.id != sub.id));
    let saved = crate::org_admin::load(app.runtime.store()).await;
    assert!(saved.agents.iter().all(|a| a.id != sub.id.as_str()));
    app.runtime.shutdown().await;
}

/// 在线给组长编小兵（D-50）：带 lead 的 create_agent，改专项职责和石雕，组长有小兵时删不掉、换不了岗位。
#[tokio::test]
async fn sub_agents_can_be_created_updated_and_deleted_online() {
    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    let text = EXAMPLE.replace("api_key_env: DEEPSEEK_API_KEY, ", "").replacen(
        "agents:",
        "  - id: spare\n    description: 备用岗位\n    model: { default: deepseek/deepseek-chat }\nagents:",
        1,
    );
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    let mut ws = connect(addr, "").await.unwrap();
    let mut n = 0;
    let mut call = async |ws: &mut Ws, body: Value| {
        n += 1;
        request(ws, n, body).await
    };

    let (r, seen) = call(
        &mut ws,
        json!({"type": "create_agent", "agent_id": "s-1", "role": "macro", "name": "核对兵", "lead": "macro-1",
               "specialty": "只核对数据口径", "charm_style": "comet", "charm_tone": "gold",
               "model": "deepseek/deepseek-reasoner"}),
    )
    .await;
    assert_eq!(r["data"]["lead"], "macro-1", "{r}");
    assert_eq!(r["data"]["charm_style"], "comet", "{r}");
    assert!(r["data"].get("lifecycle").is_none(), "常驻的不写：{r}");
    wait_for(&mut ws, &seen, |e| {
        e["type"] == "org_changed" && e["agents"].as_array().unwrap().iter().any(|a| a["id"] == "s-1")
    })
    .await;
    for (body, why) in [
        (
            json!({"type": "create_agent", "agent_id": "s-2", "role": "spare", "name": "x", "lead": "macro-1"}),
            "岗位要和组长",
        ),
        (
            json!({"type": "create_agent", "agent_id": "s-2", "role": "macro", "name": "x", "lead": "s-1"}),
            "只有两层",
        ),
        (
            json!({"type": "create_agent", "agent_id": "s-2", "role": "macro", "name": "x", "specialty": "核对"}),
            "不能写 specialty",
        ),
    ] {
        let (r, _) = call(&mut ws, body.clone()).await;
        assert_eq!(r["ok"], false, "{body}: {r}");
        assert!(r["error"].as_str().unwrap().contains(why), "{body}: {r}");
    }

    // 改石雕不用重启，改专项职责要重启；清掉换的模型。
    let (r, _) = call(
        &mut ws,
        json!({"type": "update_agent", "agent_id": "s-1", "charm_tone": "stone", "specialty": "核对口径和单位", "model": ""}),
    )
    .await;
    assert_eq!(r["data"]["charm_tone"], "stone", "{r}");
    assert_eq!(r["data"]["specialty"], "核对口径和单位", "{r}");
    assert!(r["data"].get("model").is_none(), "{r}");

    // 组长麾下还有小兵：删不掉，也换不了岗位。
    let (r, _) = call(&mut ws, json!({"type": "delete_agent", "agent_id": "macro-1"})).await;
    assert!(r["error"].as_str().unwrap().contains("麾下还有小兵：s-1"), "{r}");
    let (r, _) = call(
        &mut ws,
        json!({"type": "update_agent", "agent_id": "macro-1", "role": "spare"}),
    )
    .await;
    assert!(r["error"].as_str().unwrap().contains("麾下还有小兵：s-1"), "{r}");
    // 先删小兵，再删组长。
    let (r, _) = call(&mut ws, json!({"type": "delete_agent", "agent_id": "s-1"})).await;
    assert_eq!(r["ok"], true, "{r}");
    let (r, _) = call(&mut ws, json!({"type": "delete_agent", "agent_id": "macro-1"})).await;
    assert_eq!(r["ok"], true, "{r}");
    drop(ws);
    app.shutdown().await;
}

/// 在线改定时任务（D-46）：新建、整份校验、停用、删 ip.yaml 里的；删掉以后它指着的员工就能删；重启后还在。
#[tokio::test]
async fn schedules_can_be_changed_online() {
    let dir = tempfile::tempdir().unwrap();
    let (_db, database) = crate::config::test_database();
    let text = EXAMPLE.replace("api_key_env: DEEPSEEK_API_KEY, ", "")
        + "schedules:\n  - { id: daily, cron: \"0 9 * * *\", to: { role: macro, agent: macro-2 }, text: 早报 }\n";
    std::fs::write(dir.path().join("ip.yaml"), &text).unwrap();
    let mut c = Config::load(&dir.path().join("ip.yaml")).unwrap();
    c.database = database.clone();
    let app = App::from_config(&c).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let r = router(Some(app.clone()));
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });
    let mut ws = connect(addr, "").await.unwrap();
    let mut n = 0;
    let mut call = async |ws: &mut Ws, body: Value| {
        n += 1;
        request(ws, n, body).await
    };
    let ids = |r: &Value| -> Vec<String> {
        r["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["spec"]["id"].as_str().unwrap().to_string())
            .collect()
    };

    // 新建：立即排上下次运行。
    let weekly = json!({"id": "weekly", "description": "周报", "cron": "0 9 * * 1", "utc_offset": "+08:00",
        "to": {"role": "macro", "agent": "macro-1"}, "text": "写本周宏观周报"});
    let (r, _) = call(&mut ws, json!({"type": "save_schedule", "schedule": weekly})).await;
    assert_eq!(ids(&r), ["daily", "weekly"], "{r}");
    assert!(r["data"][1]["next_run_ms"].as_i64().is_some(), "{r}");
    // 校验和 ip.yaml 一样，不过就不动。
    for (spec, why) in [
        (json!({"id": "x", "cron": "61 * * * *", "text": "x"}), "cron"),
        (json!({"id": "x", "cron": "0 9 * * *", "text": " "}), "消息不能为空"),
        (json!({"id": "a b", "cron": "0 9 * * *", "text": "x"}), "只能包含"),
        (
            json!({"id": "x", "cron": "0 9 * * *", "text": "x", "to": {"role": "macro", "agent": "nobody"}}),
            "nobody",
        ),
        (
            json!({"id": "x", "cron": "0 9 * * *", "utc_offset": "8", "text": "x"}),
            "utc_offset",
        ),
    ] {
        let (r, _) = call(&mut ws, json!({"type": "save_schedule", "schedule": spec.clone()})).await;
        assert_eq!(r["ok"], false, "{spec}: {r}");
        assert!(r["error"].as_str().unwrap().contains(why), "{why}: {r}");
    }
    assert_eq!(app.schedules().views().len(), 2);

    // 停用 ip.yaml 里的：没有下次运行了。
    let (r, _) = call(
        &mut ws,
        json!({"type": "set_schedule_enabled", "schedule_id": "daily", "enabled": false}),
    )
    .await;
    assert_eq!(r["data"][0]["spec"]["enabled"], false, "{r}");
    assert!(r["data"][0]["next_run_ms"].is_null(), "{r}");
    let (r, _) = call(
        &mut ws,
        json!({"type": "set_schedule_enabled", "schedule_id": "nope", "enabled": true}),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");

    // 定时任务还指着 macro-2 时删不掉他；把 ip.yaml 里的定时任务删掉以后就能删。
    let (r, _) = call(&mut ws, json!({"type": "delete_agent", "agent_id": "macro-2"})).await;
    assert_eq!(r["ok"], false, "{r}");
    let (r, _) = call(&mut ws, json!({"type": "delete_schedule", "schedule_id": "daily"})).await;
    assert_eq!(ids(&r), ["weekly"], "{r}");
    let (r, _) = call(&mut ws, json!({"type": "delete_agent", "agent_id": "macro-2"})).await;
    assert_eq!(r["ok"], true, "{r}");
    // 整个替换：改 cron、改成按路由分派。
    let replaced = json!({"id": "weekly", "cron": "30 8 * * 1-5", "text": "工作日早报"});
    let (r, _) = call(&mut ws, json!({"type": "save_schedule", "schedule": replaced})).await;
    assert_eq!(r["data"][0]["spec"]["cron"], "30 8 * * 1-5", "{r}");
    assert!(r["data"][0]["spec"].get("to").is_none(), "{r}");
    drop(ws);
    app.shutdown().await;

    // 重启后照旧：ip.yaml 的 daily 删掉了，weekly 是改过的。
    let app = App::from_config(&c).await.unwrap();
    let views = app.schedules().views();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].spec.id, "weekly");
    assert_eq!(views[0].spec.cron, "30 8 * * 1-5");
    app.shutdown().await;
}

/// 对话列表（D-54）：每个对话带 `kind`；默认不带小兵的对话，`include_sub_agents` 带上，`agent_id` 只要这位员工的。
#[tokio::test]
async fn thread_list_marks_kinds_and_hides_sub_agent_threads() {
    let turns = (0..6).map(|i| ScriptedTurn::Text(format!("好的 {i}"))).collect();
    let server = start_scripted(None, None, turns).await;
    let rt = server.app.runtime();
    let role = server.app.org().role(&"macro".into()).unwrap().clone();
    rt.spawn_agent(AgentSetup {
        agent: Agent {
            id: "sub-1".into(),
            role: "macro".into(),
            name: "核对兵".into(),
            lead: Some("macro-1".into()),
            ..Default::default()
        },
        role,
        toolbox: None,
        mcp: None,
        data: None,
        engine: None,
    })
    .unwrap();
    let mut rx = rt.subscribe();
    let finished = async |rx: &mut tokio::sync::broadcast::Receiver<ip_runtime::RuntimeEvent>, who: &str| loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(&e, ip_runtime::RuntimeEvent::TurnFinished { agent_id, .. } if agent_id.as_str() == who) {
            return;
        }
    };
    let human = ip_core::Author::human("张三");
    let direct = rt
        .send(&"macro-1".into(), ip_core::ThreadId::new(), human.clone(), "看看 CPI")
        .await
        .unwrap()
        .thread_id;
    finished(&mut rx, "macro-1").await;
    let task = |who: &str| ip_runtime::NewTask {
        title: "核对口径".into(),
        assignee: Some(who.into()),
        ..Default::default()
    };
    let sub_task = rt.create_task(task("sub-1"), human.clone()).await.unwrap();
    finished(&mut rx, "sub-1").await;
    let lead_task = rt.create_task(task("macro-1"), human.clone()).await.unwrap();
    finished(&mut rx, "macro-1").await;

    let mut ws = connect(server.addr, "").await.unwrap();
    let ids = |r: &Value| -> Vec<(String, String)> {
        r["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                (
                    t["thread_id"].as_str().unwrap().to_string(),
                    t["kind"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let id = |t: &Option<ip_core::ThreadId>| t.as_ref().unwrap().to_string();
    let (r, _) = request(&mut ws, 1, json!({"type": "list_threads"})).await;
    assert_eq!(
        ids(&r),
        [
            (id(&lead_task.thread_id), "task".into()),
            (direct.to_string(), "direct".into())
        ],
        "默认不带小兵的对话：{r}"
    );
    let (r, _) = request(&mut ws, 2, json!({"type": "list_threads", "include_sub_agents": true})).await;
    assert_eq!(ids(&r)[1], (id(&sub_task.thread_id), "sub_agent".into()), "{r}");
    let (r, _) = request(&mut ws, 3, json!({"type": "list_threads", "agent_id": "sub-1"})).await;
    assert_eq!(ids(&r), [(id(&sub_task.thread_id), "sub_agent".into())], "{r}");
}
