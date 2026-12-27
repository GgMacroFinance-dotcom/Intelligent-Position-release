//! `ip desktop`（`docs/ip/desktop.md` 第 4 节、第 9 节 C3）：把编好的 `ip` 当子进程起，和 App 一样只用标准输入输出和本机端口。
//! 模型是这里起的假服务，别的都是真的。

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

const IP: &str = env!("CARGO_BIN_EXE_ip");

/// 起好的内核。丢掉时关标准输入，让它自己退，不用强杀。
struct Kernel {
    child: Child,
    stdout: BufReader<std::process::ChildStdout>,
}

impl Kernel {
    fn spawn(home: &Path, env: &[(&str, &str)]) -> Self {
        let mut child = Command::new(IP)
            .arg("desktop")
            .arg("--home")
            .arg(home)
            .env_remove("OPENIP_MODEL")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self { child, stdout }
    }

    /// 标准输出的第一行。
    fn first_line(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("不是 JSON（{e}）：{line:?}"))
    }

    /// 关标准输入，等它退。回退出状态和第一行以后标准输出里的东西。
    fn close(mut self) -> (ExitStatus, String) {
        drop(self.child.stdin.take());
        let status = wait(&mut self.child);
        let mut rest = String::new();
        self.stdout.read_to_string(&mut rest).unwrap();
        (status, rest)
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        if !std::thread::panicking() {
            wait(&mut self.child);
        }
    }
}

fn wait(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "20 秒还没退出");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 起不来时那一行的错误代码。
fn error_of(home: &Path, env: &[(&str, &str)]) -> String {
    let mut kernel = Kernel::spawn(home, env);
    let line = kernel.first_line();
    assert!(!line["message"].as_str().unwrap().is_empty(), "{line}");
    let (status, rest) = kernel.close();
    assert_eq!((status.code(), rest.as_str()), (Some(1), ""));
    line["error"].as_str().unwrap().to_owned()
}

/// 发一个 HTTP 请求，回状态码和正文。
fn get(port: u64, path: &str) -> (u16, String) {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    (response[9..12].parse().unwrap(), response)
}

/// 空目录：不用 `ip.yaml`、不用模型就能起，关了标准输入就退，什么密钥都不进日志；再起一次令牌换新的。
#[test]
fn an_empty_home_starts_and_exits_with_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("新装的");
    let mut tokens = Vec::new();
    for _ in 0..2 {
        let mut kernel = Kernel::spawn(&home, &[]);
        let ready = kernel.first_line();
        assert_eq!((&ready["ready"], &ready["protocol"]), (&json!(1), &json!(1)), "{ready}");
        assert_eq!(ready["version"], env!("CARGO_PKG_VERSION"));
        assert!(["every_command", "high_risk"].contains(&ready["shell_approval"].as_str().unwrap()));
        let port = ready["port"].as_u64().unwrap();
        assert_eq!(get(port, "/healthz").0, 200);
        assert_eq!(get(port, "/review").0, 200);
        // 令牌一直要：同一台电脑上别的程序连不上，审核页的数据也看不到。
        assert_eq!(get(port, "/api/proposals").0, 401);
        let (status, _) = get(port, "/mcp");
        assert!(status >= 400, "{status}");
        assert_eq!(error_of(&home, &[]), "home_locked");

        let (status, rest) = kernel.close();
        assert!(status.success() && rest.is_empty(), "{status} {rest:?}");
        tokens.push(ready["token"].as_str().unwrap().to_owned());
    }
    assert!(tokens[0].len() == 64 && tokens[0] != tokens[1]);
    let logs: String = std::fs::read_dir(home.join("logs"))
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    assert!(logs.contains("桌面版内核已就绪"), "{logs}");
    assert!(tokens.iter().all(|t| !logs.contains(t)), "令牌不能进日志");
}

/// App 还没等到就绪就没了：内核不留下来。
#[test]
fn exits_when_the_parent_is_gone_before_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (status, _) = Kernel::spawn(dir.path(), &[]).close();
    assert!(status.success(), "{status}");
}

/// 父进程被强杀（没机会收尾）：系统关掉管道，内核自己退。这里让一个 Python 脚本当父进程，它把内核的 pid 写出来。
#[cfg(unix)]
#[test]
fn exits_when_the_parent_is_killed() {
    let dir = tempfile::tempdir().unwrap();
    let script = "import subprocess, sys, time
p = subprocess.Popen(sys.argv[1:], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
p.stdout.readline()
print(p.pid, flush=True)
time.sleep(60)";
    let mut parent = Command::new("python3")
        .args(["-c", script, IP, "desktop", "--home"])
        .arg(dir.path())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pid = String::new();
    BufReader::new(parent.stdout.take().unwrap())
        .read_line(&mut pid)
        .unwrap();
    let pid = nix::unistd::Pid::from_raw(pid.trim().parse().unwrap());
    let alive = || nix::sys::signal::kill(pid, None).is_ok();
    assert!(alive());
    parent.kill().unwrap();
    parent.wait().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    // 没人收尸时（容器里的 1 号进程不管）进程还在表里，状态是 Z，也算退了。
    let zombie = || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.contains(") Z "));
    while alive() && !zombie() {
        assert!(Instant::now() < deadline, "父进程被强杀后内核还在");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn problems_are_reported_with_a_code() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let model =
        r#"{"endpoint":"glm","base_url":"http://127.0.0.1:9/v4","model":"m","api_key_env":"IP_TEST_EMPTY_KEY"}"#;
    assert_eq!(
        error_of(home, &[("OPENIP_MODEL", model), ("IP_TEST_EMPTY_KEY", "")]),
        "model_key_missing"
    );
    std::fs::write(home.join("ip.yaml"), "sandbox: { mode: none }\n").unwrap();
    assert_eq!(error_of(home, &[]), "config_invalid");
    std::fs::remove_file(home.join("ip.yaml")).unwrap();

    std::fs::write(home.join("ip.db"), "不是数据库".repeat(200)).unwrap();
    assert_eq!(error_of(home, &[]), "db_open_failed");
    std::fs::remove_file(home.join("ip.db")).unwrap();

    // 数据目录的位置上是一个文件。
    let file = home.join("file");
    std::fs::write(&file, "").unwrap();
    assert_eq!(error_of(&file, &[]), "home_unusable");
}

type Requests = Arc<Mutex<Vec<(String, Value)>>>;

/// 假的模型服务（Chat Completions，流式），按顺序回 `turns`，记下每次请求的 Authorization 和正文。
async fn fake_model(turns: Vec<Value>) -> (String, Requests) {
    let requests = Requests::default();
    let seen = requests.clone();
    let turns = Arc::new(Mutex::new(std::collections::VecDeque::from(turns)));
    let handler = move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| async move {
        let auth = headers
            .get("authorization")
            .map(|v| v.to_str().unwrap().to_owned())
            .unwrap_or_default();
        seen.lock().unwrap().push((auth, body));
        let delta = turns
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| json!({"content": "没有了"}));
        let finish = if delta.get("tool_calls").is_some() {
            "tool_calls"
        } else {
            "stop"
        };
        let chunk = json!({"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
        (
            [("content-type", "text/event-stream")],
            format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        )
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let router = axum::Router::new().route("/v1/chat/completions", axum::routing::post(handler));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, requests)
}

fn tool_call(name: &str, args: Value) -> Value {
    json!({"tool_calls": [{"index": 0, "id": format!("call-{name}"), "type": "function",
        "function": {"name": name, "arguments": args.to_string()}}]})
}

struct Client {
    ws: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    events: Vec<Value>,
}

impl Client {
    async fn connect(ready: &Value) -> Self {
        let url = format!(
            "ws://127.0.0.1:{}/ws?token={}",
            ready["port"],
            ready["token"].as_str().unwrap()
        );
        let (ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        Self { ws, events: Vec::new() }
    }

    async fn next(&mut self) -> Value {
        let frame = tokio::time::timeout(Duration::from_secs(20), self.ws.next())
            .await
            .expect("20 秒没有新消息");
        serde_json::from_str(frame.unwrap().unwrap().to_text().unwrap()).unwrap()
    }

    async fn request(&mut self, mut request: Value) -> Value {
        request["id"] = json!(7);
        self.ws.send(Message::text(request.to_string())).await.unwrap();
        loop {
            let frame = self.next().await;
            if frame["id"] == 7 {
                return frame;
            }
            self.events.push(frame);
        }
    }

    async fn event(&mut self, kind: &str) -> Value {
        loop {
            let frame = match self.events.is_empty() {
                true => self.next().await,
                false => self.events.remove(0),
            };
            if frame["event"]["type"] == kind {
                return frame["event"].clone();
            }
        }
    }
}

/// 一整轮：岗位写的端点不在，用 App 选的模型；员工往团队上下文提一条，再跑一条高危命令（有没有隔离都要先问人），
/// 批了才执行；人打开审核页。
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_works_with_the_embedded_team_context() {
    let (url, requests) = fake_model(vec![
        tool_call(
            "context_propose",
            json!({"action": "create", "reason": "人说的",
                "draft": {"title": "报告用中文写", "body": "所有报告用中文。", "kind": "decision", "scope": "org"}}),
        ),
        tool_call("shell", json!({"command": "rm -rf old; echo done > out.txt"})),
        json!({"content": "都办好了"}),
    ])
    .await;
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("ip.yaml"),
        r#"
roles: [{ id: writer, description: 写报告, model: { default: gone/big }, budget_per_day_usd: 3 }]
agents: [{ id: w1, role: writer, name: "小<写>", tools: true }]
"#,
    )
    .unwrap();
    assert_eq!(error_of(home.path(), &[]), "model_key_missing");

    let model = json!({"endpoint": "mine", "base_url": url, "model": "m-1", "api_key_env": "IP_TEST_MODEL_KEY"});
    let mut kernel = Kernel::spawn(
        home.path(),
        &[("OPENIP_MODEL", &model.to_string()), ("IP_TEST_MODEL_KEY", "sk-fake")],
    );
    let ready = kernel.first_line();
    assert_eq!(ready["ready"], 1, "{ready}");
    let mut client = Client::connect(&ready).await;
    let sent = client
        .request(json!({"type": "send", "agent_id": "w1", "text": "以后报告都用中文写"}))
        .await;
    assert_eq!(sent["ok"], true, "{sent}");

    let asked = client.event("approval_changed").await;
    let approval = &asked["approval"];
    assert!(
        approval["reason"]
            .as_str()
            .unwrap()
            .ends_with("rm -rf old; echo done > out.txt"),
        "{approval}"
    );
    let out = home.path().join("data/workspaces/w1/out.txt");
    assert!(!out.exists(), "没批以前不执行");
    let resolved = client
        .request(json!({"type": "resolve_approval", "approval_id": approval["id"], "choice": 0}))
        .await;
    assert_eq!(resolved["ok"], true, "{resolved}");
    client.event("turn_finished").await;
    assert!(out.exists());

    {
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert!(
            requests
                .iter()
                .all(|(auth, body)| auth == "Bearer sk-fake" && body["model"] == "m-1")
        );
        let tools = requests[0].1["tools"].to_string();
        for (name, given) in [
            ("context_search", true),
            ("context_read", true),
            ("context_propose", true),
            ("context_get", false),
            ("accept", false),
        ] {
            assert_eq!(tools.contains(&format!("\"{name}\"")), given, "{name}");
        }
        let proposed = requests[1].1["messages"].to_string();
        assert!(proposed.contains("proposal_id"), "{proposed}");
    }

    // 人要的审核页地址：本机、带登录码、每次都是新的。
    let link = client.request(json!({"type": "open_context_review"})).await;
    let url = link["data"]["url"]
        .as_str()
        .unwrap_or_else(|| panic!("{link}"))
        .to_owned();
    let start = format!("http://127.0.0.1:{}/review#login=", ready["port"]);
    assert!(url.starts_with(&start) && url.len() > start.len() + 20, "不是要的地址");
    let again = client.request(json!({"type": "open_context_review"})).await;
    assert_ne!(again["data"]["url"], url.as_str());
    drop(client);
    let (status, _) = kernel.close();
    assert!(status.success());
}

/// 正在等人批命令时退出：不用等满 60 秒，命令不执行。
#[tokio::test(flavor = "multi_thread")]
async fn exits_quickly_while_a_command_waits_for_approval() {
    let (url, _) = fake_model(vec![tool_call(
        "shell",
        json!({"command": "rm -rf x; echo no > out.txt"}),
    )])
    .await;
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("ip.yaml"),
        "roles: [{ id: r, description: 干活, model: { default: mine/m } }]\nagents: [{ id: a, role: r, name: 甲, tools: true }]\n",
    )
    .unwrap();
    let model = json!({"endpoint": "mine", "base_url": url, "model": "m"}).to_string();
    let mut kernel = Kernel::spawn(home.path(), &[("OPENIP_MODEL", &model)]);
    let ready = kernel.first_line();
    let mut client = Client::connect(&ready).await;
    client
        .request(json!({"type": "send", "agent_id": "a", "text": "做"}))
        .await;
    client.event("approval_changed").await;
    let closing = Instant::now();
    let (status, _) = kernel.close();
    assert!(status.success());
    assert!(closing.elapsed() < Duration::from_secs(10), "{:?}", closing.elapsed());
    assert!(!home.path().join("data/workspaces/a/out.txt").exists());
}

/// 在 App 里建的岗位重启后还在。换了模型提供商照样能起，存下的不动；没有价格的模型不能设每日预算。
#[tokio::test(flavor = "multi_thread")]
async fn roles_made_in_the_app_survive_a_change_of_provider() {
    let home = tempfile::tempdir().unwrap();
    let model = |name: &str| json!({"endpoint": name, "base_url": "http://127.0.0.1:9/v1", "model": "m"}).to_string();
    let mut kernel = Kernel::spawn(home.path(), &[("OPENIP_MODEL", &model("first"))]);
    let mut client = Client::connect(&kernel.first_line()).await;
    let mut role = json!({"id": "r", "description": "干活", "model": {"default": "first/m"}, "budget_per_day_usd": 5});
    let refused = client.request(json!({"type": "create_role", "role": role})).await;
    assert_eq!(refused["ok"], false, "{refused}");
    role["budget_per_day_usd"] = Value::Null;
    for request in [
        json!({"type": "create_role", "role": role}),
        json!({"type": "create_agent", "agent_id": "a", "role": "r", "name": "甲"}),
    ] {
        let reply = client.request(request).await;
        assert_eq!(reply["ok"], true, "{reply}");
    }
    drop(client);
    kernel.close();

    assert_eq!(error_of(home.path(), &[]), "model_key_missing");
    for (provider, used) in [("second", "second/m"), ("first", "first/m")] {
        let mut kernel = Kernel::spawn(home.path(), &[("OPENIP_MODEL", &model(provider))]);
        let mut client = Client::connect(&kernel.first_line()).await;
        let roles = client.request(json!({"type": "list_roles"})).await;
        assert_eq!(roles["data"][0]["model"]["default"], used, "{roles}");
        let agents = client.request(json!({"type": "list_agents"})).await;
        assert_eq!(agents["data"][0]["name"], "甲", "{agents}");
        drop(client);
        kernel.close();
    }
}

/// 换了提供商以后在 App 里编辑：只改看到的东西，被默认模型顶替的模型、没生效的预算不丢，换回来照旧。
/// App 是把看到的整个岗位改完发回来的，这里也这样做。
#[tokio::test(flavor = "multi_thread")]
async fn edits_after_a_change_of_provider_keep_what_was_set_before() {
    let home = tempfile::tempdir().unwrap();
    let first = json!({"endpoint": "first", "base_url": "http://127.0.0.1:9/v1", "model": "m",
        "prices": {"m": {"input": 1, "output": 2}, "big": {"input": 1, "output": 2}}})
    .to_string();
    let second = json!({"endpoint": "second", "base_url": "http://127.0.0.1:9/v1", "model": "m"}).to_string();
    async fn ok(client: &mut Client, request: Value) -> Value {
        let mut reply = client.request(request).await;
        assert_eq!(reply["ok"], true, "{reply}");
        reply["data"].take()
    }
    let role = json!({"id": "r", "description": "干活", "budget_per_day_usd": 5,
        "model": {"default": "first/m", "escalate": "first/big"}});
    let rules = json!({"rules": [], "semantic": {"model": "first/big"}});

    let mut kernel = Kernel::spawn(home.path(), &[("OPENIP_MODEL", &first)]);
    let mut client = Client::connect(&kernel.first_line()).await;
    ok(&mut client, json!({"type": "create_role", "role": role})).await;
    ok(&mut client, json!({"type": "save_rules", "spec": rules})).await;
    drop(client);
    kernel.close();

    let mut kernel = Kernel::spawn(home.path(), &[("OPENIP_MODEL", &second)]);
    let mut client = Client::connect(&kernel.first_line()).await;
    let mut shown = ok(&mut client, json!({"type": "list_roles"})).await[0].take();
    assert_eq!(shown["model"]["default"], "second/m", "{shown}");
    assert_eq!(shown["budget_per_day_usd"], Value::Null, "{shown}");
    shown["description"] = json!("写周报");
    let edited = ok(&mut client, json!({"type": "update_role", "role": shown})).await;
    assert_eq!(edited, shown, "回复的还是现在生效的样子");
    // 预算在没有价格的模型上新设不了，不能悄悄不生效。
    shown["budget_per_day_usd"] = json!(8);
    let refused = client.request(json!({"type": "update_role", "role": shown})).await;
    assert_eq!(refused["ok"], false, "{refused}");
    let mut spec = ok(&mut client, json!({"type": "list_rules"})).await["spec"].take();
    assert_eq!(spec["semantic"]["model"], "second/m", "{spec}");
    spec["semantic"]["min_confidence"] = json!(0.9);
    ok(&mut client, json!({"type": "save_rules", "spec": spec})).await;
    drop(client);
    kernel.close();

    let mut kernel = Kernel::spawn(home.path(), &[("OPENIP_MODEL", &first)]);
    let mut client = Client::connect(&kernel.first_line()).await;
    let back = ok(&mut client, json!({"type": "list_roles"})).await[0].take();
    assert_eq!(back["description"], "写周报");
    assert_eq!(back["model"], role["model"], "{back}");
    assert_eq!(back["budget_per_day_usd"].as_f64(), Some(5.0), "{back}");
    let spec = ok(&mut client, json!({"type": "list_rules"})).await["spec"].take();
    assert_eq!(spec["semantic"]["model"], "first/big", "{spec}");
    assert_eq!(spec["semantic"]["min_confidence"], 0.9, "{spec}");
    drop(client);
    kernel.close();
}
