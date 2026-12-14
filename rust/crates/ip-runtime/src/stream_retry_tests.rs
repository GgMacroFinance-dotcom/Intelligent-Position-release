//! 模型回复读到一半断了：这一步作废重发，最多重发 `STREAM_RETRIES` 次。

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use ip_core::{Agent, Author, Body, ModelSlot, Role, ThreadId};
use ip_models::{ChatRequest, EventStream, FinishReason, ModelClient, ModelError, ModelRegistry, StreamEvent};
use tokio::sync::{broadcast, mpsc};

use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};

/// 前 `fail_first` 次调用先吐半句再断开，之后正常回复。
struct FlakyModel {
    calls: Arc<AtomicU32>,
    fail_first: u32,
}

impl ModelClient for FlakyModel {
    fn stream(&self, _request: ChatRequest) -> EventStream {
        let (tx, rx) = mpsc::channel(8);
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let fail = call < self.fail_first;
        tokio::spawn(async move {
            if fail {
                let _ = tx.send(Ok(StreamEvent::TextDelta("半句".into()))).await;
                let _ = tx
                    .send(Err(ModelError::Interrupted("error decoding response body".into())))
                    .await;
                return;
            }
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
}

async fn start(
    fail_first: u32,
) -> (
    Runtime,
    Arc<AtomicU32>,
    broadcast::Receiver<RuntimeEvent>,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicU32::new(0));
    let mut models = ModelRegistry::new();
    models.insert(
        "fake",
        Arc::new(FlakyModel {
            calls: calls.clone(),
            fail_first,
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
    let rx = rt.subscribe();
    rt.send_with(&"a1".into(), ThreadId::new(), Author::human("张三"), "看一下", false)
        .await
        .unwrap();
    (rt, calls, rx, dir)
}

/// 等这一轮结束，返回员工写进对话的文字和失败原因（成功时为空）。
async fn finish(rx: &mut broadcast::Receiver<RuntimeEvent>) -> (Vec<String>, Option<String>) {
    let mut texts = Vec::new();
    loop {
        let e = tokio::time::timeout(Duration::from_secs(30), rx.recv())
            .await
            .expect("等这一轮结束")
            .unwrap();
        match e {
            RuntimeEvent::Message { message } => {
                if let (Author::Agent { .. }, Body::Text { text, .. }) = (&message.author, &message.body) {
                    texts.push(text.clone());
                }
            }
            RuntimeEvent::TurnFinished { .. } => return (texts, None),
            RuntimeEvent::TurnFailed { error, .. } => return (texts, Some(error)),
            _ => {}
        }
    }
}

#[tokio::test]
async fn interrupted_reply_is_resent_and_partial_text_dropped() {
    let (_rt, calls, mut rx, _dir) = start(1).await;
    let (texts, failed) = finish(&mut rx).await;
    assert_eq!(failed, None);
    assert_eq!(texts, vec!["好".to_string()], "断掉那次的半句不进对话");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn gives_up_after_retries() {
    let (_rt, calls, mut rx, _dir) = start(u32::MAX).await;
    let (texts, failed) = finish(&mut rx).await;
    let error = failed.expect("重发用完以后这一轮失败");
    assert!(error.contains("读模型回复时中断"), "{error}");
    assert!(texts.is_empty(), "{texts:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 1 + super::agent::STREAM_RETRIES);
}
