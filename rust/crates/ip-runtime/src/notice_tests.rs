//! 限流的提示（`docs/ip/m2-spec.md` D-62）：端点回 429、员工等着重试时推 `rate_limited`，这次调用结束清掉。

use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, Author, ModelSlot, Role, ThreadId};
use ip_models::{ChatRequest, EventStream, FinishReason, ModelClient, ModelRegistry, StreamEvent};
use tokio::sync::{Notify, broadcast, mpsc};

use crate::gate::{ContentionKind, QueueDisposition, ResourceContention};
use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};

/// 先报两次限流，等测试放行后再回复的假模型。
struct LimitedModel {
    release: Arc<Notify>,
}

impl ModelClient for LimitedModel {
    fn stream(&self, _request: ChatRequest) -> EventStream {
        let (tx, rx) = mpsc::channel(8);
        let release = self.release.clone();
        tokio::spawn(async move {
            let _ = tx
                .send(Ok(StreamEvent::RateLimited {
                    wait_ms: 1500,
                    attempt: 1,
                }))
                .await;
            let _ = tx
                .send(Ok(StreamEvent::RateLimited {
                    wait_ms: 4000,
                    attempt: 2,
                }))
                .await;
            release.notified().await;
            let _ = tx.send(Ok(StreamEvent::TextDelta("好".into()))).await;
            let _ = tx
                .send(Ok(StreamEvent::Done {
                    finish: FinishReason::Stop,
                    usage: None,
                }))
                .await;
        });
        rx
    }

    fn max_concurrency(&self) -> Option<usize> {
        Some(4)
    }
}

async fn next_limited(rx: &mut broadcast::Receiver<RuntimeEvent>) -> ResourceContention {
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等限流的提示")
            .unwrap();
        if let RuntimeEvent::ResourceContention { contention } = e
            && contention.kind == ContentionKind::RateLimited
        {
            return contention;
        }
    }
}

#[tokio::test]
async fn rate_limits_are_shown_while_retrying_and_cleared_after() {
    let dir = tempfile::tempdir().unwrap();
    let release = Arc::new(Notify::new());
    let mut models = ModelRegistry::new();
    models.insert(
        "fake",
        Arc::new(LimitedModel {
            release: release.clone(),
        }),
    );
    let config = RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    };
    let rt = Runtime::new(
        ip_store::testing::store_at(dir.path().join("ip.db")).await,
        models,
        config,
    );
    rt.spawn_agent(AgentSetup {
        agent: Agent {
            id: "a1".into(),
            role: "r".into(),
            name: "小宏".into(),
            ..Default::default()
        },
        role: Role {
            id: "r".into(),
            name: None,
            squad_name: None,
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
        },
        toolbox: None,
        mcp: None,
        data: None,
        engine: None,
    })
    .unwrap();
    let mut rx = rt.subscribe();
    rt.send_with(&"a1".into(), ThreadId::new(), Author::human("张三"), "看一下", false)
        .await
        .unwrap();

    // 第一次限流列上，第二次换一句原因。
    let first = next_limited(&mut rx).await;
    assert_eq!(first.endpoint, "fake");
    assert_eq!(first.capacity, 4);
    assert_eq!(first.queue.len(), 1);
    assert_eq!(first.queue[0].agent_id.as_str(), "a1");
    assert_eq!(first.queue[0].disposition, QueueDisposition::Retrying);
    assert!(
        first.queue[0].reason.contains("2 秒后第 1 次重试"),
        "{}",
        first.queue[0].reason
    );
    assert!(first.summary.contains("「fake」限流了"), "{}", first.summary);
    let second = next_limited(&mut rx).await;
    assert!(
        second.queue[0].reason.contains("4 秒后第 2 次重试"),
        "{}",
        second.queue[0].reason
    );
    assert_eq!(rt.contention(), vec![second.clone()], "连上的设备也拉得到");
    let json = serde_json::to_value(&second).unwrap();
    assert_eq!(json["kind"], "rate_limited");
    assert_eq!(json["queue"][0]["disposition"], "retrying");

    // 放行：这次调用拿到回复，提示清掉。
    release.notify_one();
    let cleared = next_limited(&mut rx).await;
    assert!(cleared.queue.is_empty() && cleared.summary.is_empty());
    assert!(rt.contention().is_empty());
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(e, RuntimeEvent::TurnFinished { .. }) {
            break;
        }
        assert!(!matches!(e, RuntimeEvent::TurnFailed { .. }), "{e:?}");
    }
}
