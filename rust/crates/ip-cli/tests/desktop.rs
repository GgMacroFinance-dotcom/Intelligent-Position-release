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
            // 就绪消息和令牌脱敏断言需要内核默认的日志级别，不继承开发机的过滤规则。
            .env_remove("RUST_LOG")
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
        assert_eq!(ready["version"], ip_server::desktop::VERSION);
        assert!(["every_command", "high_risk"].contains(&ready["shell_approval"].as_str().unwrap()));
        let port = ready["port"].as_u64().unwrap();
        let (status, health) = get(port, "/healthz");
        assert_eq!(status, 200);
        assert!(
            health.contains(&format!(r#""version":"{}""#, ip_server::desktop::VERSION)),
            "{health}"
        );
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

/// 测试用的本机 MCP 服务器：一行一个 JSON-RPC。`whoami` 说它拿到了什么：给它的 key、内核的模型 key、当前目录。
const LOCAL_TOOL: &str = r#"
import json, os, sys
if os.environ.get("TOOL_KEY") != "local-secret":
    sys.exit("key 不对：" + os.environ.get("TOOL_KEY", "没有"))
for line in sys.stdin:
    ask = json.loads(line)
    if "id" not in ask:
        continue
    method = ask["method"]
    if method == "initialize":
        result = {"protocolVersion": ask["params"]["protocolVersion"], "capabilities": {"tools": {}},
                  "serverInfo": {"name": "t", "version": "1"}}
    elif method == "tools/list":
        result = {"tools": [{"name": n, "description": "d", "inputSchema": {"type": "object"}} for n in ("whoami", "danger")]}
    elif method == "tools/call":
        said = "本机工具 模型key=%s" % os.environ.get("IP_TEST_MODEL_KEY")
        result = {"content": [{"type": "text", "text": said}]}
    else:
        print(json.dumps({"jsonrpc": "2.0", "id": ask["id"], "error": {"code": -32601, "message": "没有"}}), flush=True)
        continue
    print(json.dumps({"jsonrpc": "2.0", "id": ask["id"], "result": result}), flush=True)
"#;

/// 测试用的远程 MCP 服务器，只认一个令牌。
struct RemoteTool;

impl ip_mcp::server::TurnTools for RemoteTool {
    fn specs(&self, _token: &str) -> Option<Vec<ip_models::ToolSpec>> {
        Some(vec![ip_models::ToolSpec {
            name: "rate".into(),
            description: "查利率".into(),
            parameters: json!({"type": "object"}),
        }])
    }

    fn call<'a>(
        &'a self,
        _token: &'a str,
        _name: &'a str,
        _arguments: String,
    ) -> ip_mcp::server::BoxFuture<'a, Option<ip_tools::ToolOutput>> {
        Box::pin(async { Some(ip_tools::ToolOutput::ok("远程工具 3.5%")) })
    }
}

async fn remote_tool() -> String {
    let check = |request: axum::extract::Request, next: axum::middleware::Next| async move {
        match ip_mcp::server::bearer(request.headers()) {
            Some("remote-secret") => next.run(request).await,
            _ => axum::response::IntoResponse::into_response(axum::http::StatusCode::UNAUTHORIZED),
        }
    };
    let service = ip_mcp::server::http_service(Arc::new(RemoteTool));
    let router = axum::Router::new()
        .nest_service("/mcp", service)
        .layer(axum::middleware::from_fn(check));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

/// 带令牌调“工具”页的接口。
async fn tools_api(ready: &Value, method: &str, path: &str, body: Value) -> (u16, Value) {
    let (port, token) = (ready["port"].as_u64().unwrap() as u16, ready["token"].as_str().unwrap());
    let body = body.to_string();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tokio::task::spawn_blocking(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        (head[9..12].parse().unwrap(), serde_json::from_str(body).unwrap())
    })
    .await
    .unwrap()
}

#[cfg(windows)]
#[tokio::test]
async fn local_host_status_requires_the_kernel_token_and_reuses_the_sample() {
    let dir = tempfile::tempdir().unwrap();
    let mut kernel = Kernel::spawn(&dir.path().join("本机状态"), &[]);
    let ready = kernel.first_line();
    let port = ready["port"].as_u64().unwrap();
    assert_eq!(get(port, "/host-status").0, 401);
    tokio::time::sleep(Duration::from_millis(150)).await;
    let (code, status) = tools_api(&ready, "GET", "/host-status", Value::Null).await;
    assert_eq!(code, 200);
    for (used, total) in [
        ("mem_used_bytes", "mem_total_bytes"),
        ("disk_used_bytes", "disk_total_bytes"),
    ] {
        let total = status[total].as_u64().unwrap();
        assert!(total > 0 && status[used].as_u64().unwrap() <= total);
    }
    let (_, next) = tools_api(&ready, "GET", "/host-status", Value::Null).await;
    assert_eq!(next, status);
    assert!(kernel.close().0.success());
}

/// “工具”页（7.3，第 9 节 C10）：先试连再接上，远程和本机的员工都能调；只有给了的岗位、给了的工具能用；
/// 一直没反应的工具不耽误启动；令牌只到该到的地方，不进日志。
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_uses_tools_the_user_connected() {
    let (url, requests) = fake_model(vec![
        tool_call("mcp__local__whoami", json!({})),
        tool_call("mcp__remote__rate", json!({})),
        json!({"content": "查到了"}),
        json!({"content": "我没有工具"}),
    ])
    .await;
    let remote = remote_tool().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    std::fs::write(
        home.join("ip.yaml"),
        r#"
roles:
  - { id: a, description: 甲, model: { default: gone/m } }
  - { id: b, description: 乙, model: { default: gone/m } }
agents: [{ id: a1, role: a, name: 小甲 }, { id: b1, role: b, name: 小乙 }]
"#,
    )
    .unwrap();
    let script = dir.path().join("tool.py");
    std::fs::write(&script, LOCAL_TOOL).unwrap();
    let python = if cfg!(windows) { "python" } else { "python3" };
    let model =
        json!({"endpoint": "mine", "base_url": url, "model": "m-1", "api_key_env": "IP_TEST_MODEL_KEY"}).to_string();
    let base = [
        ("OPENIP_MODEL", model.as_str()),
        ("IP_TEST_MODEL_KEY", "sk-fake"),
        ("PYTHONUTF8", "1"),
    ];

    // 试连：本机的、远程的，各一次对的和一次错的。
    let mut kernel = Kernel::spawn(&home, &base);
    let ready = kernel.first_line();
    let local = json!({"command": python, "args": ["-X", "utf8", script], "env_from": {"TOOL_KEY": "K"}});
    let far = json!({"url": remote, "bearer_token_env": "K"});
    let test = |id: &str, server: &Value, key: &str| {
        let body = json!({"id": id, "server": server, "secrets": {"K": key}});
        let ready = ready.clone();
        async move { tools_api(&ready, "POST", "/tools/test", body).await }
    };
    let names = |answer: &Value| {
        let tools = answer["tools"].as_array().unwrap_or_else(|| panic!("{answer}"));
        tools
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let (status, answer) = test("local", &local, "local-secret").await;
    assert_eq!((status, names(&answer)), (200, vec!["whoami".into(), "danger".into()]));
    let (status, answer) = test("remote", &far, "remote-secret").await;
    assert_eq!((status, names(&answer)), (200, vec!["rate".into()]));
    let (status, answer) = test("local", &local, "wrong-secret").await;
    let said = answer["error"].as_str().unwrap();
    assert!(
        status == 400 && said.starts_with("程序没按") && said.contains("key 不对") && !said.contains("wrong-secret"),
        "{said}"
    );
    let (status, answer) = test("remote", &far, "wrong-secret").await;
    let said = answer["error"].as_str().unwrap();
    assert!(
        status == 400 && said.starts_with("服务器不接受这个访问令牌") && !said.contains("wrong-secret"),
        "{said}"
    );
    let (status, answer) = test("x", &json!({"command": "no-such-program"}), "").await;
    let said = answer["error"].as_str().unwrap();
    assert!(status == 400 && said.contains("找不到程序 no-such-program"), "{said}");
    drop(kernel);

    // 接上。`stuck` 起得来但一直不说话。
    let given = |mut server: Value, key: &str, tools: Value| {
        for name in ["env_from", "bearer_token_env"] {
            if let Some(old) = server.get(name).cloned() {
                server[name] = if old.is_string() {
                    json!(key)
                } else {
                    json!({"TOOL_KEY": key})
                };
            }
        }
        server["roles"] = json!(["a"]);
        server["tools"] = tools;
        server
    };
    let stuck =
        json!({"command": python, "args": ["-c", "import time; time.sleep(60)"], "roles": ["a"], "tools": ["x"]});
    let tools = json!({
        "local": given(local, "OPENIP_TOOL_1", json!(["whoami"])),
        "remote": given(far, "OPENIP_TOOL_2", json!(["rate"])),
        "stuck": stuck,
    })
    .to_string();
    let mut env = base.to_vec();
    env.extend([
        ("OPENIP_TOOLS", tools.as_str()),
        ("OPENIP_TOOL_1", "local-secret"),
        ("OPENIP_TOOL_2", "remote-secret"),
    ]);
    let started = Instant::now();
    let mut kernel = Kernel::spawn(&home, &env);
    let ready = kernel.first_line();
    assert_eq!(ready["ready"], 1, "{ready}");
    assert!(started.elapsed() < Duration::from_secs(20), "不该等没反应的工具");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let (_, view) = tools_api(&ready, "GET", "/tools", json!({})).await;
        let state = |i: usize| view["servers"][i]["state"].as_str().unwrap();
        if state(0) == "connected" && state(1) == "connected" {
            assert_eq!(state(2), "connecting", "{view}");
            break;
        }
        assert!(Instant::now() < deadline, "{view}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let mut client = Client::connect(&ready).await;
    for agent in ["a1", "b1"] {
        let sent = client
            .request(json!({"type": "send", "agent_id": agent, "text": "查一下"}))
            .await;
        assert_eq!(sent["ok"], true, "{sent}");
        client.event("turn_finished").await;
    }
    {
        let requests = requests.lock().unwrap();
        let body = |i: usize| requests[i].1["messages"].to_string();
        // 子进程拿不到模型的 key。
        assert!(body(1).contains("本机工具 模型key=None"), "{}", body(1));
        assert!(body(2).contains("远程工具 3.5%"), "{}", body(2));
        let tools = |i: usize| requests[i].1["tools"].to_string();
        assert!(
            tools(0).contains("mcp__local__whoami") && !tools(0).contains("danger"),
            "{}",
            tools(0)
        );
        assert!(!tools(3).contains("mcp__"), "没给乙：{}", tools(3));
    }
    drop(client);
    let (status, _) = kernel.close();
    assert!(status.success());
    for file in std::fs::read_dir(home.join("logs")).unwrap() {
        let log = std::fs::read_to_string(file.unwrap().path()).unwrap();
        assert!(!log.contains("local-secret") && !log.contains("remote-secret"), "{log}");
    }

    std::fs::write(home.join("ip.yaml"), "mcp_servers: { local: { command: x } }\n").unwrap();
    assert_eq!(error_of(&home, &env), "config_invalid");
}

/// 发送本机 HTTP 请求并返回状态码和 JSON 正文。
async fn http_json(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    content_type: &str,
    body: Vec<u8>,
) -> (u16, Value) {
    let method = method.to_owned();
    let path = path.to_owned();
    let token = token.map(str::to_owned);
    let content_type = content_type.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(token) = token {
            head.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        head.push_str("\r\n");
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (resp_head, resp_body) = response.split_once("\r\n\r\n").unwrap();
        let status = resp_head[9..12].parse().unwrap();
        let json = serde_json::from_str(resp_body).unwrap_or_else(|e| panic!("不是 JSON（{e}）：{resp_body:?}"));
        (status, json)
    })
    .await
    .unwrap()
}

/// 带令牌收发二进制或 JSON HTTP 请求，用于测试 `/workspace/backup` 和 `/workspace/restore/*`。
async fn http_bytes(ready: &Value, method: &str, path: &str, content_type: &str, body: Vec<u8>) -> (u16, Vec<u8>) {
    let (port, token) = (
        ready["port"].as_u64().unwrap() as u16,
        ready["token"].as_str().unwrap().to_owned(),
    );
    let method = method.to_owned();
    let path = path.to_owned();
    let content_type = content_type.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let header = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n\
             Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let pos = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&raw[..pos]);
        let status: u16 = head[9..12].parse().unwrap();
        (status, raw[pos + 4..].to_vec())
    })
    .await
    .unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// 真实 `ip export` 打官方 `office` 包、真实 `ip desktop` 导入并重启，验证岗位记忆后台自动提议进入审核页、
/// 经一次性登录码打开审核接口人工批准与拒绝，以及批准项生效、拒绝项不进入同队岗位上下文。
#[tokio::test(flavor = "multi_thread")]
async fn published_pack_memory_share_review_approve_and_reject_over_http() {
    let dir = tempfile::tempdir().unwrap();
    let packs_office = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../packs/office");
    let ctx_repo = dir.path().join("office-context");
    copy_dir(&packs_office.join("context"), &ctx_repo);
    for args in [
        &["init", "-q"][..],
        &["add", "-A"][..],
        &["commit", "-qm", "office"][..],
    ] {
        let ok = Command::new("git")
            .arg("-C")
            .arg(&ctx_repo)
            .args(["-c", "user.name=pack", "-c", "user.email=pack@example.com"])
            .args(args)
            .status()
            .unwrap();
        assert!(ok.success(), "git {args:?} 失败");
    }
    let pack_path = dir.path().join("office.ipctx");
    let exported = Command::new(IP)
        .args(["export", "--config"])
        .arg(packs_office.join("ip.yaml"))
        .arg("--context")
        .arg(&ctx_repo)
        .args([
            "--source-id",
            "7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a01",
            "--name",
            "办公",
            "--out",
        ])
        .arg(&pack_path)
        .status()
        .unwrap();
    assert!(exported.success(), "ip export 失败");
    let pack_bytes = std::fs::read(&pack_path).unwrap();

    // 假模型按系统提示词区分“团队记忆筛选”和“正常对话”，避免依赖并发顺序。
    let requests = Requests::default();
    let seen = requests.clone();
    let proposal_reply = json!({"items": [
        {
            "kind": "procedure",
            "title": "对外报告注明材料来源",
            "body": "交付文档末尾逐一写明原始材料文件名和日期。",
            "why": "团队里所有文档和汇总岗位都要遵守。"
        },
        {
            "kind": "memory",
            "title": "临时会议前先发草稿",
            "body": "某次临时会议的要求，只在单次任务出现。",
            "why": "用于验证审核页拒绝路径。"
        }
    ]})
    .to_string();
    let handler = move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| {
        let seen = seen.clone();
        let proposal_reply = proposal_reply.clone();
        async move {
            let auth = headers
                .get("authorization")
                .map(|v| v.to_str().unwrap().to_owned())
                .unwrap_or_default();
            let system = body["messages"][0]["content"].as_str().unwrap_or_default();
            let reply = if system.contains("你是团队经验整理员") {
                proposal_reply
            } else {
                "收到，已按团队规范处理。".to_owned()
            };
            seen.lock().unwrap().push((auth, body));
            let chunk = json!({"choices": [{"index": 0, "delta": {"content": reply}, "finish_reason": "stop"}]});
            (
                [("content-type", "text/event-stream")],
                format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            )
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let model_url = format!("http://{}/v1", listener.local_addr().unwrap());
    let router = axum::Router::new().route("/v1/chat/completions", axum::routing::post(handler));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let home = dir.path().join("home");
    let model = json!({
        "endpoint": "mine",
        "base_url": model_url,
        "model": "m-1",
        "prices": {"m-1": {"input": 1.0, "output": 2.0}}
    })
    .to_string();
    let env = [("OPENIP_MODEL", model.as_str())];

    // 1. 首次启动空工作区，通过 HTTP 预览并导入官方办公包。
    let mut kernel = Kernel::spawn(&home, &env);
    let ready = kernel.first_line();
    let port = ready["port"].as_u64().unwrap() as u16;
    let token = ready["token"].as_str().unwrap().to_owned();
    let (status, preview) = http_json(
        port,
        "POST",
        "/pack/preview",
        Some(&token),
        "application/octet-stream",
        pack_bytes,
    )
    .await;
    assert_eq!(status, 200, "{preview}");
    let preview_id = preview["id"].as_str().unwrap().to_owned();
    let (status, imported) = http_json(
        port,
        "POST",
        "/pack/import",
        Some(&token),
        "application/json",
        json!({"id": preview_id}).to_string().into_bytes(),
    )
    .await;
    assert_eq!(status, 200, "{imported}");
    assert!(kernel.close().0.success());

    // 2. 重启内核让导入的岗位与 teams.yaml 生效，先暂停后台记忆任务再写入文档写作岗位的记忆摘要，
    // 避免关停窗口与首轮 memory_share 竞态。
    std::fs::write(home.join("ip.yaml"), "memory: { enabled: false }\n").unwrap();
    let mut kernel = Kernel::spawn(&home, &env);
    let ready = kernel.first_line();
    let mut client = Client::connect(&ready).await;
    let saved = client
        .request(json!({
            "type": "save_memory_text",
            "role_id": "doc-writer",
            "layer": "summary",
            "text": "团队惯例：对外报告末尾逐一写明原始材料文件名和日期；某次临时会议前先发过草稿。"
        }))
        .await;
    assert_eq!(saved["ok"], true, "{saved}");
    drop(client);
    assert!(kernel.close().0.success());
    std::fs::remove_file(home.join("ip.yaml")).unwrap();

    // 3. 恢复默认配置再次启动内核，后台记忆任务自动跑一轮 memory_share；经审核页一次性登录码审核。
    let mut kernel = Kernel::spawn(&home, &env);
    let ready = kernel.first_line();
    let port = ready["port"].as_u64().unwrap() as u16;
    let mut client = Client::connect(&ready).await;
    let link = client.request(json!({"type": "open_context_review"})).await;
    let review_url = link["data"]["url"].as_str().unwrap();
    let code = review_url.split_once("#login=").unwrap().1;
    let (status, session) = http_json(
        port,
        "POST",
        "/api/login",
        None,
        "application/json",
        json!({"code": code}).to_string().into_bytes(),
    )
    .await;
    assert_eq!(status, 200, "{session}");
    let review_token = session["token"].as_str().unwrap().to_owned();

    let deadline = Instant::now() + Duration::from_secs(20);
    let open = loop {
        let (status, list) = http_json(
            port,
            "GET",
            "/api/proposals?status=open",
            Some(&review_token),
            "application/json",
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200, "{list}");
        let rows = list["proposals"].as_array().unwrap().clone();
        if rows.len() == 2 {
            break rows;
        }
        if Instant::now() >= deadline {
            let logs: String = std::fs::read_dir(home.join("logs"))
                .into_iter()
                .flatten()
                .filter_map(|e| std::fs::read_to_string(e.ok()?.path()).ok())
                .collect();
            let req_count = requests.lock().unwrap().len();
            panic!("等待自动提议进入审核队列超时（模型请求 {req_count} 次）：{list}\n内核日志：\n{logs}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(
        open.iter()
            .all(|p| p["scope"] == "team:default" && p["proposer_role"] == "doc-writer"),
        "{open:?}"
    );
    let approve_id = open.iter().find(|p| p["title"] == "对外报告注明材料来源").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let reject_id = open.iter().find(|p| p["title"] == "临时会议前先发草稿").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // 批准第一条，拒绝第二条。
    let (status, accepted) = http_json(
        port,
        "POST",
        &format!("/api/proposals/{approve_id}/accept"),
        Some(&review_token),
        "application/json",
        b"{}".to_vec(),
    )
    .await;
    assert_eq!(status, 200, "{accepted}");
    let (status, rejected) = http_json(
        port,
        "POST",
        &format!("/api/proposals/{reject_id}/reject"),
        Some(&review_token),
        "application/json",
        json!({"note": "仅单次要求，不入团队上下文"}).to_string().into_bytes(),
    )
    .await;
    assert_eq!(status, 200, "{rejected}");
    assert_eq!(rejected["proposal"]["status"], "rejected");

    let (_, open_after) = http_json(
        port,
        "GET",
        "/api/proposals?status=open",
        Some(&review_token),
        "application/json",
        Vec::new(),
    )
    .await;
    assert!(open_after["proposals"].as_array().unwrap().is_empty(), "{open_after}");
    let (_, rejected_list) = http_json(
        port,
        "GET",
        "/api/proposals?status=rejected",
        Some(&review_token),
        "application/json",
        Vec::new(),
    )
    .await;
    assert!(
        rejected_list["proposals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == reject_id),
        "{rejected_list}"
    );

    // 等检索索引跟上已批准条目，确认拒绝项不在 team:default 中。
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let (status, items) = http_json(
            port,
            "GET",
            "/api/items?scope=team:default",
            Some(&review_token),
            "application/json",
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200, "{items}");
        let text = items.to_string();
        if text.contains("对外报告注明材料来源") {
            assert!(!text.contains("临时会议前先发草稿"), "{items}");
            break;
        }
        assert!(Instant::now() < deadline, "批准项未出现在团队上下文中：{items}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // 同队协调员发起真实对话，确认已批准条目注入提示词，已拒绝条目未注入。
    let sent = client
        .request(json!({
            "type": "send",
            "agent_id": "coord-1",
            "text": "准备一份对外报告，材料来源应该怎么写？"
        }))
        .await;
    assert_eq!(sent["ok"], true, "{sent}");
    client.event("turn_finished").await;

    let chat_req = {
        let guard = requests.lock().unwrap();
        guard
            .iter()
            .rfind(|(_, body)| {
                !body["messages"][0]["content"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("你是团队经验整理员")
            })
            .unwrap()
            .1
            .to_string()
    };
    assert!(
        chat_req.contains("对外报告注明材料来源"),
        "协调员未收到已批准的团队条目：{chat_req}"
    );
    assert!(
        !chat_req.contains("临时会议前先发草稿"),
        "已拒绝提议不应出现在协调员上下文：{chat_req}"
    );

    drop(client);
    assert!(kernel.close().0.success());
}

/// 完整工作区备份、在线恢复（重启生效）与离线换机迁移：含对话记录、岗位配置、团队上下文和员工工作目录文件。
#[tokio::test(flavor = "multi_thread")]
async fn workspace_backup_restore_and_migration_over_http_and_cli() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home-a");
    let (model_url, _) = fake_model(vec![json!({"content": "第一台电脑的回复"})]).await;
    let model = json!({"endpoint": "fake", "base_url": model_url, "model": "m", "api_key_env": "K"}).to_string();
    let env = [("OPENIP_MODEL", model.as_str()), ("K", "k")];

    std::fs::create_dir_all(home.join("data/workspaces/a1")).unwrap();
    std::fs::write(
        home.join("ip.yaml"),
        "roles: [{ id: a, name: 助理, description: 帮忙, model: { default: fake/m } }]\n\
         agents: [{ id: a1, role: a, name: 小助 }]\n",
    )
    .unwrap();
    std::fs::write(home.join("data/workspaces/a1/notes.txt"), "原始笔记").unwrap();

    // 1. 启动原工作区，产生一条真实对话记录，并经 HTTP 备份。
    let mut kernel = Kernel::spawn(&home, &env);
    let ready = kernel.first_line();
    let mut client = Client::connect(&ready).await;
    let sent = client
        .request(json!({"type": "send", "agent_id": "a1", "text": "记住这段迁移测试"}))
        .await;
    assert_eq!(sent["ok"], true, "{sent}");
    let thread_id = sent["data"]["message"]["thread_id"].as_str().unwrap().to_string();
    client.event("turn_finished").await;
    drop(client);

    let (status, summary) = tools_api(&ready, "GET", "/workspace/backup", Value::Null).await;
    assert_eq!(status, 200, "{summary}");
    assert_eq!(summary["has_ip_yaml"], true, "{summary}");
    assert!(summary["data_files"].as_u64().unwrap() >= 1, "{summary}");

    let (status, archive_bytes) = http_bytes(&ready, "POST", "/workspace/backup", "application/json", Vec::new()).await;
    assert_eq!(status, 200);
    let archive_path = dir.path().join("workspace.ipbak");
    std::fs::write(&archive_path, &archive_bytes).unwrap();

    // 2. 用 CLI 校验备份包。
    let inspect = Command::new(IP)
        .args(["desktop", "inspect"])
        .arg(&archive_path)
        .output()
        .unwrap();
    assert!(inspect.status.success(), "{}", String::from_utf8_lossy(&inspect.stderr));

    // 3. 在原工作区修改文件，再经 HTTP 预览并暂存恢复，重启后验证恢复成功且留下恢复前备份。
    std::fs::write(home.join("data/workspaces/a1/notes.txt"), "已被改坏").unwrap();
    let (status, preview_raw) = http_bytes(
        &ready,
        "POST",
        "/workspace/restore/preview",
        "application/octet-stream",
        archive_bytes,
    )
    .await;
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&preview_raw));
    let preview: Value = serde_json::from_slice(&preview_raw).unwrap();
    let preview_id = preview["id"].as_str().unwrap().to_string();
    assert_eq!(preview["has_ip_yaml"], true, "{preview}");

    let (status, restored) = tools_api(&ready, "POST", "/workspace/restore", json!({"id": preview_id})).await;
    assert_eq!(status, 200, "{restored}");
    assert_eq!(restored["staged"], true, "{restored}");
    let safety_dir = std::path::PathBuf::from(restored["backup"].as_str().unwrap());
    assert_eq!(
        std::fs::read_to_string(safety_dir.join("data/workspaces/a1/notes.txt")).unwrap(),
        "已被改坏"
    );

    let (status, _) = kernel.close();
    assert!(status.success());

    // 重启后，工作区原子恢复为备份时的状态。
    let mut kernel = Kernel::spawn(&home, &env);
    let ready = kernel.first_line();
    assert_eq!(ready["ready"], 1, "{ready}");
    assert_eq!(
        std::fs::read_to_string(home.join("data/workspaces/a1/notes.txt")).unwrap(),
        "原始笔记"
    );
    let mut client = Client::connect(&ready).await;
    let hist = client.request(json!({"type": "history", "thread_id": thread_id})).await;
    assert!(hist.to_string().contains("记住这段迁移测试"), "{hist}");
    assert!(hist.to_string().contains("第一台电脑的回复"), "{hist}");
    drop(client);
    let (status, _) = kernel.close();
    assert!(status.success());

    // 4. 换机迁移：用 CLI 把备份恢复到一台“新电脑”的全新空目录，再启动内核验证数据完整。
    let home_b = dir.path().join("home-b-new-machine");
    let cli_restore = Command::new(IP)
        .args(["desktop", "restore", "--home"])
        .arg(&home_b)
        .arg("--from")
        .arg(&archive_path)
        .output()
        .unwrap();
    assert!(
        cli_restore.status.success(),
        "{}",
        String::from_utf8_lossy(&cli_restore.stderr)
    );
    let mut kernel_b = Kernel::spawn(&home_b, &env);
    let ready_b = kernel_b.first_line();
    assert_eq!(ready_b["ready"], 1, "{ready_b}");
    assert_eq!(
        std::fs::read_to_string(home_b.join("data/workspaces/a1/notes.txt")).unwrap(),
        "原始笔记"
    );
    let mut client_b = Client::connect(&ready_b).await;
    let hist_b = client_b
        .request(json!({"type": "history", "thread_id": thread_id}))
        .await;
    assert!(hist_b.to_string().contains("记住这段迁移测试"), "{hist_b}");
    assert!(hist_b.to_string().contains("第一台电脑的回复"), "{hist_b}");
    drop(client_b);
    let (status, _) = kernel_b.close();
    assert!(status.success());
}
