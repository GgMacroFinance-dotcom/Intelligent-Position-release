//! 人发的附件放进员工的工作目录（`docs/ip/m2-spec.md` D-58）：有工作目录的员工的工具、外部引擎都能打开，
//! 给模型的消息里写上路径；没有工作目录的员工不放。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ip_core::{Agent, Attachment, Author, ModelSlot, Role, ThreadId};
use ip_models::{ChatMessage, ModelRegistry, ScriptedModel, ScriptedTurn};
use ip_tools::{Limits, Sandbox, Toolbox};

use crate::engine::{BoxFuture, Engine, TurnContext, TurnReport};
use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};

fn role() -> Role {
    Role {
        id: "r".into(),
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

fn att(id: &str, name: &str, mime: &str, bytes: u64) -> Attachment {
    Attachment {
        id: id.into(),
        name: name.into(),
        mime: mime.into(),
        bytes,
    }
}

/// 记下每一轮的输入和看到的工作目录的假引擎。
#[derive(Default)]
struct RecordingEngine {
    inputs: Mutex<Vec<String>>,
}

impl Engine for RecordingEngine {
    fn kind(&self) -> &str {
        "fake"
    }

    fn turn_timeout(&self) -> Duration {
        Duration::from_secs(10)
    }

    fn turn<'a>(&'a self, ctx: TurnContext<'a>) -> BoxFuture<'a, TurnReport> {
        Box::pin(async move {
            self.inputs.lock().unwrap().push(ctx.input.to_string());
            let _ = ctx.sink.append(ip_core::Body::text("好")).await;
            TurnReport {
                steps: 1,
                ..TurnReport::default()
            }
        })
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    workspace: tempfile::TempDir,
    rt: Runtime,
    model: Arc<ScriptedModel>,
    engine: Arc<RecordingEngine>,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let model = Arc::new(ScriptedModel::new([ScriptedTurn::Text("好".into())]));
    let mut models = ModelRegistry::new();
    models.insert("fake", model.clone());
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
    let engine = Arc::new(RecordingEngine::default());
    let agent = |id: &str| Agent {
        id: id.into(),
        role: "r".into(),
        name: format!("员工{id}"),
        ..Default::default()
    };
    let engine_ws = workspace.path().join("engine");
    std::fs::create_dir_all(&engine_ws).unwrap();
    let tooled_ws = workspace.path().join("tooled");
    std::fs::create_dir_all(&tooled_ws).unwrap();
    for (id, toolbox, engine) in [
        (
            "tooled",
            Some(Toolbox::new(&tooled_ws, Sandbox::None, Limits::default()).unwrap()),
            None,
        ),
        ("plain", None, None),
        (
            "engine",
            Some(Toolbox::new(&engine_ws, Sandbox::None, Limits::default()).unwrap()),
            Some(engine.clone() as Arc<dyn Engine>),
        ),
    ] {
        rt.spawn_agent(AgentSetup {
            agent: agent(id),
            role: role(),
            toolbox,
            mcp: None,
            data: None,
            engine,
        })
        .unwrap();
    }
    Fixture {
        _dir: dir,
        workspace,
        rt,
        model,
        engine,
    }
}

/// 存两个附件（一个 PDF 带转出来的文字），发给这位员工，等这一轮做完。
async fn send_files(f: &Fixture, to: &str, thread: ThreadId) -> Vec<Attachment> {
    let md = att(&format!("{to}-md"), "要点.md", "text/markdown", 6);
    let pdf = att(&format!("{to}-pdf"), "季报.pdf", ip_core::MIME_PDF, 5);
    let store = f.rt.store();
    store
        .put_attachment(md.clone(), "h".into(), "要点".as_bytes().to_vec(), "张三", 1)
        .await
        .unwrap();
    store
        .put_attachment_with_text(
            pdf.clone(),
            "h".into(),
            b"%PDF-".to_vec(),
            Some("一季度".into()),
            "张三",
            1,
        )
        .await
        .unwrap();
    let mut rx = f.rt.subscribe();
    f.rt.send_attached(
        &to.into(),
        thread,
        Author::human("张三"),
        "看一下",
        vec![md.clone(), pdf.clone()],
        false,
    )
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
    vec![md, pdf]
}

fn last_user(model: &ScriptedModel) -> String {
    match model.requests().last().unwrap().messages.last().unwrap() {
        ChatMessage::User { content, .. } => content.clone(),
        other => panic!("不是 user 消息：{other:?}"),
    }
}

#[tokio::test]
async fn tooled_agents_get_the_files_in_their_workspace_and_the_model_gets_the_paths() {
    let f = fixture().await;
    let files = send_files(&f, "tooled", ThreadId::new()).await;
    let ws = f.workspace.path().join("tooled");
    assert_eq!(
        std::fs::read(ws.join("attachments/tooled-md/要点.md")).unwrap(),
        "要点".as_bytes()
    );
    assert_eq!(
        std::fs::read(ws.join("attachments/tooled-pdf/季报.pdf")).unwrap(),
        b"%PDF-"
    );
    let content = last_user(&f.model);
    assert!(
        content.contains("[附件「要点.md」的原文件在你的工作目录：attachments/tooled-md/要点.md]"),
        "{content}"
    );
    assert!(
        content.contains("[附件「季报.pdf」的原文件在你的工作目录：attachments/tooled-pdf/季报.pdf]"),
        "{content}"
    );
    assert!(content.contains("一季度"), "转出来的文字照样给：{content}");
    assert_eq!(files.len(), 2);
}

#[tokio::test]
async fn agents_without_a_workspace_get_no_files_and_no_paths() {
    let f = fixture().await;
    send_files(&f, "plain", ThreadId::new()).await;
    let content = last_user(&f.model);
    assert!(!content.contains("工作目录"), "{content}");
    assert!(content.contains("要点"), "文字附件照样给：{content}");
}

#[tokio::test]
async fn engines_find_the_files_in_their_workspace() {
    let f = fixture().await;
    send_files(&f, "engine", ThreadId::new()).await;
    let ws = f.workspace.path().join("engine");
    assert!(ws.join("attachments/engine-md/要点.md").is_file());
    assert!(ws.join("attachments/engine-pdf/季报.pdf").is_file());
    let input = f.engine.inputs.lock().unwrap().last().unwrap().clone();
    assert!(
        input.contains(
            "[人发的附件已经放进你的工作目录：要点.md：attachments/engine-md/要点.md、季报.pdf：attachments/engine-pdf/季报.pdf]"
        ),
        "{input}"
    );
}

/// 删除附件（D-61）：工作目录里放进去的副本删掉；之后的一轮不再放回去，模型看到“已经被管理员删除”。
#[tokio::test]
async fn deleted_attachments_leave_the_workspace_and_the_prompt() {
    let f = fixture().await;
    let thread = ThreadId::new();
    send_files(&f, "tooled", thread.clone()).await;
    let ws = f.workspace.path().join("tooled");
    assert!(ws.join("attachments/tooled-pdf/季报.pdf").is_file());
    let store = f.rt.store();
    store
        .delete_attachment(&"tooled-pdf".into(), "管理员", 2)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(f.rt.remove_attachment_copies(&"tooled-pdf".into()).await, 1);
    assert!(!ws.join("attachments/tooled-pdf").exists());
    assert!(ws.join("attachments/tooled-md/要点.md").is_file(), "别的附件不动");
    assert_eq!(
        f.rt.remove_attachment_copies(&"tooled-pdf".into()).await,
        0,
        "删过就没了"
    );

    // 同一个对话再来一轮：删掉的不放回去，模型知道它删了。
    let mut rx = f.rt.subscribe();
    f.rt.send_attached(&"tooled".into(), thread, Author::human("张三"), "继续", vec![], false)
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
    assert!(!ws.join("attachments/tooled-pdf").exists(), "删掉的不放回去");
    let request = f.model.requests().last().unwrap().clone();
    let all: String = request
        .messages
        .iter()
        .filter_map(|m| match m {
            ChatMessage::User { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("附件「季报.pdf」（5 字节）已经被管理员删除"), "{all}");
    assert!(!all.contains("一季度"), "转出来的文字也不给了：{all}");
    assert!(!all.contains("attachments/tooled-pdf"), "{all}");
    assert!(all.contains("attachments/tooled-md/要点.md"), "{all}");
}
