//! 人发的附件交给模型（D-51）：文字附件写进消息，图片在端点能看图时附上，其余写一句说明。

use std::sync::Arc;
use std::time::Duration;

use ip_core::{Agent, Attachment, Author, Message, ModelSlot, Role, ThreadId};
use ip_models::{ChatMessage, ModelRegistry, ScriptedModel, ScriptedTurn};

use crate::prompt::{self, Files};
use crate::{AgentSetup, Runtime, RuntimeConfig, RuntimeEvent};

fn me() -> Agent {
    Agent {
        id: "a1".into(),
        role: "r".into(),
        name: "员工".into(),
        celestial_style: None,
        ..Default::default()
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

fn from_human(text: &str, attachments: Vec<Attachment>) -> Message {
    Message::with_attachments("t".into(), Author::human("张三"), text, attachments)
}

fn user(m: &ChatMessage) -> (&str, usize) {
    match m {
        ChatMessage::User { content, images } => (content.as_str(), images.len()),
        other => panic!("不是 user 消息：{other:?}"),
    }
}

#[test]
fn text_attachments_are_inlined_and_long_ones_cut() {
    let long = "字".repeat(prompt::ATTACHMENT_TEXT_CHARS + 5);
    let history = vec![from_human(
        "看看这两份",
        vec![
            att("x1", "说明.md", "text/markdown", 9),
            att("x2", "长.txt", "text/plain", long.len() as u64),
        ],
    )];
    let mut files = Files::default();
    files.data.insert("x1".into(), "# 第一节".as_bytes().to_vec());
    files.data.insert("x2".into(), long.into_bytes());
    let out = prompt::history_with(&me(), &history, 0, &files);
    let (content, images) = user(&out[0]);
    assert_eq!(images, 0);
    assert!(content.contains("看看这两份"), "{content}");
    assert!(
        content.contains("----- 附件「说明.md」（9 字节）开始 -----\n# 第一节\n----- 附件「说明.md」结束 -----"),
        "{content}"
    );
    assert!(content.contains("…（后面还有 5 个字，没给你）"), "{content}");
}

#[test]
fn images_go_to_models_that_can_see_them_newest_first() {
    // 10 张图，每张 1 字节：能看图时只附最近的 8 张。
    let mut history = Vec::new();
    for i in 0..10 {
        history.push(from_human(
            &format!("图 {i}"),
            vec![att(&format!("i{i}"), &format!("{i}.png"), "image/png", 1)],
        ));
    }
    let mut files = Files {
        images: true,
        ..Files::default()
    };
    for id in prompt::wanted_attachments(&history, true) {
        files.data.insert(id, vec![0x89]);
    }
    assert_eq!(files.data.len(), prompt::MAX_IMAGES, "只取要附上的图");
    let out = prompt::history_with(&me(), &history, 0, &files);
    let attached: Vec<usize> = out.iter().map(|m| user(m).1).collect();
    assert_eq!(attached, [0, 0, 1, 1, 1, 1, 1, 1, 1, 1]);
    assert!(user(&out[0]).0.contains("较早的图这一轮没再附上"));
    assert!(user(&out[9]).0.contains("见这条消息里的图"));
    match &out[9] {
        ChatMessage::User { images, .. } => {
            assert_eq!(images[0].mime, "image/png");
            assert_eq!(images[0].data_base64, "iQ==");
        }
        _ => unreachable!(),
    }

    // 不能看图的端点：一张都不取，只写说明。
    assert!(prompt::wanted_attachments(&history, false).is_empty());
    let out = prompt::history_with(&me(), &history, 0, &Files::default());
    assert!(out.iter().all(|m| user(m).1 == 0));
    assert!(user(&out[9]).0.contains("你用的模型看不了图"));
}

#[test]
fn other_files_and_missing_content_get_a_note() {
    let history = vec![from_human(
        "",
        vec![
            att("z", "数据.zip", "application/octet-stream", 2048),
            att("t", "丢了.txt", "text/plain", 3),
            att("p", "扫描件.pdf", ip_core::MIME_PDF, 4096),
        ],
    )];
    let out = prompt::history_with(&me(), &history, 0, &Files::default());
    let (content, _) = user(&out[0]);
    assert!(
        content
            .contains("[附件「数据.zip」：application/octet-stream（2 KB）。这种文件现在交不给你看，只知道有这个文件]"),
        "{content}"
    );
    assert!(
        content.contains("[附件「丢了.txt」：文字（3 字节），内容读不出来]"),
        "{content}"
    );
    // 没转出字的 PDF（扫描件、加密的、坏了，D-56）。
    assert!(
        content.contains(
            "[附件「扫描件.pdf」：PDF（4 KB）。没能转出文字（可能是扫描件、加密的或者坏了），只知道有这个文件]"
        ),
        "{content}"
    );
    // 压缩和外部引擎用的纯文本记录：写上附件名。
    let text = prompt::transcript(None, &history, 0);
    assert!(
        text.contains(
            "[附件：数据.zip（application/octet-stream，2 KB）、丢了.txt（文字，3 字节）、扫描件.pdf（PDF，4 KB）]"
        ),
        "{text}"
    );
}

/// PDF、Word 上传时转出来的文字（D-56）：当文字附件写进消息，太长的截掉；只取要用的。
#[test]
fn documents_are_given_as_their_text() {
    let long = "页".repeat(prompt::ATTACHMENT_TEXT_CHARS + 7);
    let history = vec![from_human(
        "看看这两份",
        vec![
            att("p", "季报.pdf", ip_core::MIME_PDF, 3 * 1024 * 1024),
            att("w", "纪要.docx", ip_core::MIME_DOCX, 2048),
            att("i", "图.png", "image/png", 10),
        ],
    )];
    assert_eq!(
        prompt::wanted_documents(&history),
        vec![ip_core::AttachmentId::from("p"), "w".into()],
        "只有 PDF、Word"
    );
    assert!(prompt::wanted_attachments(&history, false).is_empty(), "文档不取原文件");
    let mut files = Files::default();
    files.texts.insert("p".into(), "一季度 CPI 同比 2.9%".into());
    files.texts.insert("w".into(), long);
    let out = prompt::history_with(&me(), &history, 0, &files);
    let (content, _) = user(&out[0]);
    assert!(
        content.contains("----- 附件「季报.pdf」（PDF，3.0 MB，转成了文字）开始 -----\n一季度 CPI 同比 2.9%\n----- 附件「季报.pdf」结束 -----"),
        "{content}"
    );
    assert!(
        content.contains("----- 附件「纪要.docx」（Word 文档，2 KB，转成了文字）开始 -----"),
        "{content}"
    );
    assert!(content.contains("…（后面还有 7 个字，没给你）"), "{content}");
}

async fn runtime(model: Arc<ScriptedModel>) -> (tempfile::TempDir, Runtime) {
    let dir = tempfile::tempdir().unwrap();
    let store = ip_store::testing::store_at(dir.path().join("ip.db")).await;
    let mut models = ModelRegistry::new();
    models.insert("fake", model);
    let config = RuntimeConfig {
        memory: crate::memory::MemoryConfig {
            enabled: false,
            ..crate::memory::MemoryConfig::default()
        },
        ..RuntimeConfig::default()
    };
    let runtime = Runtime::new(store, models, config);
    runtime
        .spawn_agent(AgentSetup {
            agent: me(),
            role: Role {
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
            },
            toolbox: None,
            mcp: None,
            data: None,
            engine: None,
        })
        .unwrap();
    (dir, runtime)
}

/// 存两个附件、发一条带附件的消息，等这一轮做完，回模型收到的最后一条 user 消息。
async fn send_with_files(model: Arc<ScriptedModel>) -> ChatMessage {
    let (_dir, rt) = runtime(model.clone()).await;
    let png = att("img-1", "图.png", "image/png", 4);
    let md = att("doc-1", "要点.md", "text/markdown", 6);
    rt.store()
        .put_attachment(png.clone(), "h".into(), b"\x89PNG".to_vec(), "张三", 1)
        .await
        .unwrap();
    rt.store()
        .put_attachment(md.clone(), "h".into(), "要点".as_bytes().to_vec(), "张三", 1)
        .await
        .unwrap();
    let mut rx = rt.subscribe();
    let sent = rt
        .send_attached(
            &"a1".into(),
            ThreadId::new(),
            Author::human("张三"),
            "看一下",
            vec![png, md],
            false,
        )
        .await
        .unwrap();
    assert!(matches!(&sent.body, ip_core::Body::Text { attachments, .. } if attachments.len() == 2));
    loop {
        let e = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("等这一轮结束")
            .unwrap();
        if matches!(e, RuntimeEvent::TurnFinished { .. } | RuntimeEvent::TurnFailed { .. }) {
            break;
        }
    }
    let requests = model.requests();
    requests[0].messages.last().unwrap().clone()
}

#[tokio::test]
async fn a_turn_hands_document_text_to_the_model() {
    let model = Arc::new(ScriptedModel::new([ScriptedTurn::Text("好".into())]));
    let (_dir, rt) = runtime(model.clone()).await;
    let pdf = att("pdf-1", "季报.pdf", ip_core::MIME_PDF, 2048);
    let scan = att("pdf-2", "扫描.pdf", ip_core::MIME_PDF, 4096);
    rt.store()
        .put_attachment_with_text(
            pdf.clone(),
            "h".into(),
            b"%PDF-".to_vec(),
            Some("一季度 CPI 同比 2.9%".into()),
            "张三",
            1,
        )
        .await
        .unwrap();
    rt.store()
        .put_attachment_with_text(scan.clone(), "h".into(), b"%PDF-".to_vec(), None, "张三", 1)
        .await
        .unwrap();
    let mut rx = rt.subscribe();
    rt.send_attached(
        &"a1".into(),
        ThreadId::new(),
        Author::human("张三"),
        "看一下",
        vec![pdf, scan],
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
    let last = model.requests()[0].messages.last().unwrap().clone();
    let (content, images) = user(&last);
    assert_eq!(images, 0);
    assert!(
        content.contains("（PDF，2 KB，转成了文字）开始 -----\n一季度 CPI 同比 2.9%"),
        "{content}"
    );
    assert!(
        content.contains("[附件「扫描.pdf」：PDF（4 KB）。没能转出文字"),
        "{content}"
    );
}

#[tokio::test]
async fn a_turn_hands_the_files_to_the_model() {
    let seeing = Arc::new(ScriptedModel::new([ScriptedTurn::Text("好".into())]).with_images());
    let last = send_with_files(seeing).await;
    let (content, images) = user(&last);
    assert_eq!(images, 1);
    assert!(content.contains("看一下"), "{content}");
    assert!(content.contains("见这条消息里的图"), "{content}");
    assert!(
        content.contains("----- 附件「要点.md」（6 字节）开始 -----\n要点\n"),
        "{content}"
    );

    let blind = Arc::new(ScriptedModel::new([ScriptedTurn::Text("好".into())]));
    let last = send_with_files(blind).await;
    let (content, images) = user(&last);
    assert_eq!(images, 0);
    assert!(content.contains("你用的模型看不了图"), "{content}");
    assert!(content.contains("要点"), "文字附件照样给：{content}");
}
