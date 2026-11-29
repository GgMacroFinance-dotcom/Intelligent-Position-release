//! 按员工记账和员工的只读能力（`docs/ip/m2-spec.md` D-53，桌面外壳后端适配清单第 14 项）。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, Author, ModelSlot, Role, ThreadId};
use ip_mcp::McpHub;
use ip_models::{ModelRegistry, Price, ScriptedModel, ScriptedTurn, Usage};
use ip_tools::{Limits, Sandbox, Toolbox};

use crate::engine::{BoxFuture, Engine, TurnContext, TurnReport};
use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};

fn role() -> Role {
    Role {
        id: "researcher".into(),
        name: None,
        description: "测试岗位".into(),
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

fn agent(id: &str) -> Agent {
    Agent {
        id: id.into(),
        role: "researcher".into(),
        name: format!("员工{id}"),
        ..Default::default()
    }
}

fn setup(id: &str) -> AgentSetup {
    AgentSetup {
        agent: agent(id),
        role: role(),
        toolbox: None,
        mcp: None,
        data: None,
        engine: None,
    }
}

const USAGE: Usage = Usage {
    prompt_tokens: 1000,
    completion_tokens: 50,
    cached_tokens: 0,
    cache_write_tokens: 0,
};

/// 发一条消息，等这一轮做完。
async fn turn(rt: &Runtime, id: &str) {
    let mut rx = rt.subscribe();
    rt.send(&id.into(), ThreadId::new(), Author::human("张三"), "写点东西")
        .await
        .unwrap();
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等这一轮结束")
            .unwrap();
        if matches!(e, RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. }) {
            break;
        }
    }
}

/// 同一个岗位的两位员工各记各的，岗位的账是两人加起来；重启后接着累计。
#[tokio::test]
async fn spend_is_tallied_per_agent_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let make = async || {
        let mut models = ModelRegistry::new();
        let model = ScriptedModel::new([ScriptedTurn::Text("好的".into())]).with_usage(USAGE);
        models.insert("fake", Arc::new(model));
        // 输入每百万 1 美元、输出 2 美元：一轮 1000 + 50 token = 0.0011 美元。
        models.set_price(
            "fake/m",
            Price {
                input: 1.0,
                cached_input: None,
                output: 2.0,
                cache_write: None,
            },
        );
        let rt = Runtime::new(
            ip_store::testing::store_at(dir.path().join("ip.db")).await,
            models,
            RuntimeConfig::default(),
        );
        rt.spawn_agent(setup("a1")).unwrap();
        rt.spawn_agent(setup("a2")).unwrap();
        rt
    };
    let rt = make().await;
    assert!(rt.spend_today().await.unwrap().by_agent.is_empty());
    turn(&rt, "a1").await;
    turn(&rt, "a1").await;
    turn(&rt, "a2").await;
    let today = rt.spend_today().await.unwrap();
    let a1 = &today.by_agent[&"a1".into()];
    let a2 = &today.by_agent[&"a2".into()];
    assert!((a1.usd - 0.0022).abs() < 1e-9, "{today:?}");
    assert_eq!((a1.tokens.prompt_tokens, a1.tokens.completion_tokens), (2000, 100));
    assert!((a2.usd - 0.0011).abs() < 1e-9, "{today:?}");
    assert_eq!(a2.tokens.prompt_tokens, 1000);
    assert!(
        (today.roles[&"researcher".into()] - 0.0033).abs() < 1e-9,
        "岗位是两人加起来"
    );
    assert_eq!(today.tokens[&"researcher".into()].prompt_tokens, 3000);
    rt.shutdown().await;
    drop(rt);

    let rt = make().await;
    assert!((rt.spend_today().await.unwrap().by_agent[&"a2".into()].usd - 0.0011).abs() < 1e-9);
    turn(&rt, "a2").await;
    let today = rt.spend_today().await.unwrap();
    assert!((today.by_agent[&"a2".into()].usd - 0.0022).abs() < 1e-9, "{today:?}");
    assert_eq!(today.by_agent[&"a1".into()].tokens.prompt_tokens, 2000);
}

/// 什么都不做的假引擎，只为看 `engine_kind`。
struct IdleEngine;

impl Engine for IdleEngine {
    fn kind(&self) -> &str {
        "codex"
    }

    fn turn_timeout(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn turn<'a>(&'a self, _ctx: TurnContext<'a>) -> BoxFuture<'a, TurnReport> {
        Box::pin(async { TurnReport::default() })
    }
}

/// 列员工时带上他实际拿到的能力：工具箱、外部引擎、岗位能用的 MCP 服务器（连没连上都算）。
/// 配置里带进来的值不算数。
#[tokio::test]
async fn listed_agents_show_what_they_actually_have() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let mut models = ModelRegistry::new();
    models.insert("fake", Arc::new(ScriptedModel::new([])));
    let rt = Runtime::new(
        ip_store::testing::store_at(dir.path().join("ip.db")).await,
        models,
        RuntimeConfig::default(),
    );
    // 两个连不上的服务器：一个只给 ops，一个谁都能用。
    let configs = BTreeMap::from([
        (
            "ops-only".to_string(),
            ip_mcp::ServerConfig {
                command: "/nonexistent/mcp-server".into(),
                roles: vec!["ops".into()],
                ..ip_mcp::ServerConfig::default()
            },
        ),
        (
            "shared".to_string(),
            ip_mcp::ServerConfig {
                command: "/nonexistent/mcp-server".into(),
                ..ip_mcp::ServerConfig::default()
            },
        ),
    ]);
    let hub = Arc::new(McpHub::connect(&configs).await.unwrap());

    let mut claims = agent("plain");
    claims.tools_enabled = true;
    claims.engine_kind = Some("假的".into());
    claims.mcp_servers = vec!["假的".into()];
    rt.spawn_agent(AgentSetup {
        agent: claims,
        ..setup("plain")
    })
    .unwrap();
    rt.spawn_agent(AgentSetup {
        toolbox: Some(Toolbox::new(workspace.path(), Sandbox::None, Limits::default()).unwrap()),
        mcp: Some(hub),
        ..setup("tooled")
    })
    .unwrap();
    rt.spawn_agent(AgentSetup {
        engine: Some(Arc::new(IdleEngine)),
        ..setup("engine")
    })
    .unwrap();

    let listed: BTreeMap<String, Agent> = rt.agents().into_iter().map(|a| (a.id.to_string(), a)).collect();
    let plain = &listed["plain"];
    assert!(
        !plain.tools_enabled && plain.engine_kind.is_none() && plain.mcp_servers.is_empty(),
        "{plain:?}"
    );
    let tooled = &listed["tooled"];
    assert!(tooled.tools_enabled);
    assert_eq!(tooled.mcp_servers, ["shared"], "只给 ops 的不列");
    assert_eq!(listed["engine"].engine_kind.as_deref(), Some("codex"));

    // 协议里：没有的不带。
    let json = serde_json::to_value(&listed["tooled"]).unwrap();
    assert_eq!(json["tools_enabled"], true);
    assert_eq!(json["mcp_servers"], serde_json::json!(["shared"]));
    assert!(json.get("engine_kind").is_none(), "{json}");
    let json = serde_json::to_value(plain).unwrap();
    assert!(
        json.get("tools_enabled").is_none() && json.get("mcp_servers").is_none(),
        "{json}"
    );

    // 改星图形态不丢能力。
    let mut looks = agent("tooled");
    looks.celestial_style = Some("mars".into());
    let changed = rt.set_agent_looks(&looks).unwrap();
    assert!(changed.tools_enabled);
    assert_eq!(changed.mcp_servers, ["shared"]);
}
