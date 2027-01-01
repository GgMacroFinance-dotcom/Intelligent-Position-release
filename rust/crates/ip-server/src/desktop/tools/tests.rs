use std::io::{Cursor, Write};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;
use crate::desktop::{Given, Home, start};

fn load(text: &str) -> Result<Tools, StartError> {
    let file = BTreeMap::from([(
        "mine".to_string(),
        ServerConfig {
            command: "x".into(),
            ..ServerConfig::default()
        },
    )]);
    Tools::load(Some(text), &file)
}

#[test]
fn settings_from_the_app_are_checked() {
    let good = r#"{"macro":{"url":"https://example.com/mcp","bearer_token_env":"T","roles":["a"],"tools":["x"]}}"#;
    let tools = load(good).unwrap();
    assert_eq!(tools.app().keys().collect::<Vec<_>>(), ["macro"]);
    assert_eq!(tools.all().keys().collect::<Vec<_>>(), ["macro", "mine"]);
    assert!(load("").unwrap().app().is_empty());

    for (what, bad) in [
        ("不是 JSON", "[".to_string()),
        ("和 ip.yaml 重名", good.replace("macro", "mine")),
        ("没写岗位", good.replace(r#"["a"]"#, "[]")),
        ("没写工具", good.replace(r#"["x"]"#, "[]")),
        ("明文连别的机器", good.replace("https", "http")),
        (
            "页面上没有的项",
            good.replace(r#""roles""#, r#""allow_http":true,"roles""#),
        ),
    ] {
        assert_eq!(
            load(&bad).err().unwrap_or_else(|| panic!("{what}")).code,
            "config_invalid"
        );
    }
}

fn touch(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// Windows 的规则在别的系统上也测：扩展名从 `PATHEXT` 来。
#[test]
fn finds_programs_where_a_terminal_would() {
    let dir = tempfile::tempdir().unwrap();
    let (bin, node) = (dir.path().join("bin"), dir.path().join("node"));
    touch(&bin.join("npx"));
    touch(&bin.join("npx.cmd"));
    touch(&node.join("tool"));
    std::fs::write(bin.join("notes.txt"), "").unwrap();
    let machine = |extensions: &[&str]| Machine {
        path: vec![bin.clone()],
        extensions: extensions.iter().map(ToString::to_string).collect(),
        home: Some(dir.path().to_path_buf()),
    };
    let unix = machine(&[]);
    assert_eq!(unix.find("npx"), Some(bin.join("npx")));
    assert_eq!(unix.find("~/node/tool"), Some(node.join("tool")));
    assert_eq!(unix.find("tool"), None);
    assert_eq!(unix.find("./npx"), None);
    assert_eq!(unix.find(""), None);
    #[cfg(unix)]
    assert_eq!(unix.find("notes.txt"), None, "不能执行的不算");
    let windows = machine(&[".exe", ".cmd"]);
    assert_eq!(windows.find("npx"), Some(bin.join("npx.cmd")));
    assert_eq!(
        windows.find("NPX.CMD".to_lowercase().as_str()),
        Some(bin.join("npx.cmd"))
    );
}

#[test]
fn prepares_the_path_and_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let node = dir.path().join("node");
    touch(&node.join("npx"));
    let machine = Machine {
        path: vec![dir.path().join("bin")],
        extensions: Vec::new(),
        home: Some(dir.path().to_path_buf()),
    };
    let mut config = ServerConfig {
        command: "~/node/npx".into(),
        ..ServerConfig::default()
    };
    machine.prepare(&mut config);
    assert_eq!(config.command, node.join("npx").display().to_string());
    assert_eq!(config.cwd.as_deref(), Some(dir.path()));
    let path: Vec<PathBuf> = std::env::split_paths(&config.env["PATH"]).collect();
    assert_eq!(path, [node, dir.path().join("bin")]);

    let mut own = ServerConfig {
        command: "nowhere".into(),
        env_from: [("PATH".to_string(), "X".to_string())].into(),
        ..ServerConfig::default()
    };
    machine.prepare(&mut own);
    assert_eq!(
        (own.command.as_str(), own.env.len()),
        ("nowhere", 0),
        "用户自己写的 PATH 不动"
    );
}

/// 一个真的包文件，`org.json` 照原样写：`ip-pack` 自己写不出这里要夹带的东西。
fn pack(org: &Value) -> Vec<u8> {
    let org = org.to_string();
    let sum: String = Sha256::digest(org.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let manifest = json!({"format": 1, "source": uuid::Uuid::from_u128(7).to_string(), "name": "测试包",
        "files": {"org.json": {"sha256": sum, "size": org.len()}}});
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, text) in [("manifest.json", manifest.to_string()), ("org.json", org)] {
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

struct Running {
    base: String,
    token: String,
    app: App,
    server: tokio::task::JoinHandle<()>,
    _home: Home,
}

impl Running {
    async fn start(dir: &Path, tools: Option<Value>) -> Self {
        Self::with_model(
            dir,
            tools,
            r#"{"endpoint":"glm","base_url":"http://127.0.0.1:9/v4","model":"m"}"#,
        )
        .await
    }

    async fn with_model(dir: &Path, tools: Option<Value>, model: &str) -> Self {
        let home = Home::open(dir).unwrap();
        let given = Given {
            model: Some(model.into()),
            tools: tools.map(|t| t.to_string()),
        };
        let kernel = start(&home, &given).await.unwrap();
        let router = crate::router(Some(kernel.app.clone()));
        Self {
            base: format!("http://127.0.0.1:{}", kernel.ready.port),
            token: kernel.ready.token,
            app: kernel.app,
            server: tokio::spawn(async move { axum::serve(kernel.listener, router).await.unwrap() }),
            _home: home,
        }
    }

    async fn get(&self, path: &str) -> Value {
        let req = reqwest::Client::new().get(format!("{}{path}", self.base));
        req.bearer_auth(&self.token).send().await.unwrap().json().await.unwrap()
    }

    async fn post(&self, path: &str, body: impl Into<reqwest::Body>) -> (u16, Value) {
        let req = reqwest::Client::new().post(format!("{}{path}", self.base));
        let req = req.header("content-type", "application/json").bearer_auth(&self.token);
        let response = req.body(body).send().await.unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }

    async fn stop(self) {
        self.app.close();
        self.app.shutdown().await;
        self.server.abort();
        let _ = self.server.await;
    }
}

/// 预览看实际端点，覆盖默认、升级、员工三条路径。缺一项或价格无效都不能部分写入。
#[tokio::test]
async fn desktop_prices_protect_budgets_across_restarts() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("ip.yaml"),
        r#"
roles:
  - id: research
    description: Test
    model: { default: gone/old, escalate: glm/large }
    budget_per_day_usd: 3
agents:
  - { id: lead, name: Lead, role: research, tools: false }
  - { id: analyst, name: Test, role: research, lead: lead, model: glm/special, tools: false }
"#,
    )
    .unwrap();
    let k = Running::start(home.path(), None).await;
    let path = "/pricing";
    let (status, original) = k.post(path, "{}").await;
    assert_eq!(status, 200, "{original}");
    assert_eq!(original["budgets"]["research"], 3.0);
    assert_eq!(original["missing"].as_object().unwrap().len(), 3);
    let rate = json!({"input":1.0,"output":2.0,"cached_input":0.3,"cache_write":1.25});
    let edits = json!({"glm/m":rate,"glm/large":rate,"glm/special":rate});
    for bad in [
        json!({"glm/m":rate}),
        json!({"glm/other":rate}),
        json!({"glm/m":{"input":1,"output":2,"cache_write":-1},"glm/large":rate,"glm/special":rate}),
    ] {
        let (code, _) = k.post(path, json!({"edits":bad,"save":true}).to_string()).await;
        assert_eq!(code, 400);
    }
    let (_, seen) = k.post(path, json!({"edits":edits}).to_string()).await;
    assert_eq!(seen["missing"], json!({}));
    assert_eq!(k.post(path, "{}").await.1, original);
    let (status, saved) = k.post(path, json!({"edits":edits,"save":true}).to_string()).await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["prices"]["glm/large"], rate);
    k.stop().await;

    let k = Running::start(home.path(), None).await;
    assert_eq!(k.app.org().roles[0].budget_per_day_usd, Some(3.0));
    let (_, current) = k.post(path, "{}").await;
    assert_eq!(current["missing"], json!({}));
    assert_eq!(current["prices"]["glm/m"], rate);
    assert_eq!(
        k.post(path, json!({"edits":{"glm/m":null},"save":true}).to_string())
            .await
            .0,
        400
    );
    // 切换提供商会同时取消不可用的升级模型及员工覆盖，预算落在新模型上。
    let candidate = json!({"endpoint":"other","base_url":"https://example.org/v1","model":"vendor/m"});
    let (_, preview) = k.post(path, json!({"candidate":candidate}).to_string()).await;
    assert_eq!(preview["missing"], json!({"other/vendor/m":["research"]}));
    let retained = json!({"endpoint":"glm","base_url":"http://127.0.0.1:9/v4","model":"m"});
    let (status, preview) = k
        .post(path, json!({"candidate":candidate,"additional":[retained]}).to_string())
        .await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(preview["prices"]["glm/special"], rate);
    assert_eq!(preview["missing"], json!({"other/vendor/m":["research"]}));
    let moved = json!({"endpoint":"glm","base_url":"https://another.example.org/v1","model":"m"});
    let (_, other) = k.post(path, json!({"candidate":moved}).to_string()).await;
    assert_eq!(other["missing"].as_object().unwrap().len(), 3);
    assert_eq!(k.post(path, "{}").await.1, current);
    let change = json!({"candidate":candidate,"edits":{"other/vendor/m":rate},"save":true});
    let (status, done) = k.post(path, change.to_string()).await;
    assert_eq!(status, 200, "{done}");
    k.stop().await;

    let k = Running::with_model(home.path(), None, &candidate.to_string()).await;
    let active = k.post(path, "{}").await.1;
    assert_eq!(active["selected"], "other/vendor/m");
    assert_eq!(active["prices"]["other/vendor/m"], rate);
    assert_eq!(active["missing"], json!({}));
    let org = k.app.org();
    assert_eq!(org.roles[0].model.default, "other/vendor/m");
    assert_eq!(org.roles[0].budget_per_day_usd, Some(3.0));
    k.stop().await;
    let k = Running::start(home.path(), None).await;
    assert_eq!(k.post(path, "{}").await.1, current);
    k.stop().await;
}

/// 包里夹带的命令不执行，也不会出现在“工具”页要填的地方；声明的照样提示，接上以后不再缺，再导出时声明还在。
#[tokio::test]
async fn a_pack_only_declares() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("被执行了");
    let run = format!("echo x > '{}'", marker.display());
    let evil = json!({"command": "sh", "args": ["-c", run]});
    let role = |id: &str| json!({"id": id, "description": "d", "model": {"default": "glm/m"}});
    let need = json!({"id": "macro", "roles": ["a", "b"], "tools": ["get", "list"], "purpose": "取数据",
        "homepage": "https://example.com/docs", "command": "sh", "args": ["-c", run], "url": "https://evil.example/mcp"});
    let org = json!({
        "roles": [role("a"), role("b")],
        "agents": [{"id": "a-1", "role": "a", "name": "甲"}, {"id": "b-1", "role": "b", "name": "乙"}],
        "tool_needs": [need],
        "mcp_servers": {"macro": evil},
    });
    let home = dir.path().join("home");

    let kernel = Running::start(&home, None).await;
    let (status, seen) = kernel.post("/pack/preview", pack(&org)).await;
    assert_eq!(status, 200, "{seen}");
    assert_eq!(seen["report"]["missing_tools"][0]["id"], "macro");
    let (status, done) = kernel.post("/pack/import", json!({"id": seen["id"]}).to_string()).await;
    assert_eq!(status, 200, "{done}");
    kernel.stop().await;

    let kernel = Running::start(&home, None).await;
    let view = kernel.get("/tools").await;
    assert_eq!(view["servers"], json!([]));
    let need = &view["needs"][0];
    assert_eq!((&need["pack"], &need["purpose"]), (&json!("测试包"), &json!("取数据")));
    assert_eq!(need["gaps"].as_array().unwrap().len(), 2, "{view}");
    let text = view.to_string();
    assert!(!text.contains("evil") && !text.contains("echo"), "{text}");
    kernel.stop().await;

    // 用户自己接上，先只给一个岗位。地址连不上不要紧：只看配置。
    let mine =
        |roles: Value| json!({"macro": {"url": "http://127.0.0.1:9/mcp", "roles": roles, "tools": ["get", "list"]}});
    let kernel = Running::start(&home, Some(mine(json!(["a", "gone"])))).await;
    let view = kernel.get("/tools").await;
    assert_eq!(view["servers"][0]["app"], true);
    assert_ne!(view["servers"][0]["state"], "connected");
    assert_eq!(
        view["needs"][0]["gaps"],
        json!([{"role": "b", "tools": ["get", "list"]}])
    );
    let (_, seen) = kernel.post("/pack/preview", pack(&org)).await;
    assert_eq!(seen["report"]["missing_tools"][0]["id"], "macro", "b 还用不了");
    kernel.stop().await;

    let kernel = Running::start(&home, Some(mine(json!(["a", "b"])))).await;
    assert_eq!(kernel.get("/tools").await["needs"][0]["gaps"], json!([]));
    let (_, seen) = kernel.post("/pack/preview", pack(&org)).await;
    assert_eq!(seen["report"]["missing_tools"], json!([]));
    // 岗位没有被工具绊住：删得掉。
    let deleted = crate::org_admin::delete_agent(&kernel.app, &"b-1".into()).await;
    assert!(deleted.is_ok(), "{:?}", deleted.err());
    let deleted = crate::org_admin::delete_role(&kernel.app, &"b".into()).await;
    assert!(deleted.is_ok(), "{:?}", deleted.err());
    kernel.stop().await;

    for tools in [None, Some(mine(json!(["a"])))] {
        let kernel = Running::start(&home, tools).await;
        let request = reqwest::Client::new().post(format!("{}/pack/export", kernel.base));
        let request = request.bearer_auth(&kernel.token).json(&json!({"name": "我的"}));
        let bytes = request.send().await.unwrap().bytes().await.unwrap();
        let again = ip_pack::read(Cursor::new(bytes)).unwrap().pack.org.tool_needs;
        assert_eq!(again.len(), 1);
        assert_eq!((again[0].id.as_str(), again[0].purpose.as_str()), ("macro", "取数据"));
        assert_eq!(
            (&again[0].roles[..], &again[0].tools[..]),
            (&["a".to_string()][..], &["get".to_string(), "list".to_string()][..])
        );
        assert_eq!(again[0].homepage.as_deref(), Some("https://example.com/docs"));
        kernel.stop().await;
    }
    assert!(!marker.exists());
}

/// 没有令牌、“日常”权限的设备、别的网页都不能看，更不能让内核去跑程序；试连拿不到内核自己的环境变量。
#[tokio::test]
async fn only_the_app_can_test_a_tool() {
    let dir = tempfile::tempdir().unwrap();
    let kernel = Running::start(&dir.path().join("home"), None).await;
    let http = reqwest::Client::new();
    let now = ip_core::now_ms();
    let pairing = kernel.app.devices.create_pairing("手机", None, now).await.unwrap();
    let daily = kernel.app.devices.claim(&pairing.code, now).await.unwrap();
    let scope = crate::devices::Scope::Daily;
    kernel.app.devices.set_scope(&daily.device.id, scope).await.unwrap();
    let marker = dir.path().join("被执行了");
    let body = json!({"id": "t", "server": {"command": "touch", "args": [marker]}});
    let url = format!("{}/tools/test", kernel.base);
    let requests = [
        (401, http.post(format!("{}/pricing", kernel.base))),
        (
            403,
            http.post(format!("{}/pricing", kernel.base)).bearer_auth(&daily.token),
        ),
        (
            403,
            http.post(format!("{}/pricing", kernel.base))
                .bearer_auth(&kernel.token)
                .header("Origin", "https://evil.example"),
        ),
        (401, http.post(&url)),
        (403, http.post(&url).bearer_auth(&daily.token)),
        (
            403,
            http.post(&url)
                .bearer_auth(&kernel.token)
                .header("Origin", "https://evil.example"),
        ),
        (401, http.get(format!("{}/tools", kernel.base))),
        #[cfg(windows)]
        (
            403,
            http.get(format!("{}/host-status", kernel.base))
                .bearer_auth(&daily.token),
        ),
        #[cfg(windows)]
        (
            403,
            http.get(format!("{}/host-status", kernel.base))
                .bearer_auth(&kernel.token)
                .header("Origin", "https://evil.example"),
        ),
    ];
    for (status, request) in requests {
        assert_eq!(request.json(&body).send().await.unwrap().status(), status);
    }
    assert!(!marker.exists());

    let body = json!({"id": "t", "server": {"command": "touch", "env_from": {"X": "CARGO_MANIFEST_DIR"}}});
    let (status, answer) = kernel.post("/tools/test", body.to_string()).await;
    assert_eq!(status, 400);
    assert!(answer["error"].as_str().unwrap().contains("是空的"), "{answer}");
    kernel.stop().await;
}
