//! 人随消息发的附件（`docs/ip/m2-spec.md` D-51，桌面外壳后端适配清单第 6 项）。
//!
//! App 经 `/ws` 上传（`upload_attachment`，内容用 base64），和别的请求一样带着设备令牌、按设备权限检查，
//! 不另开 HTTP 端点。主机按内容认类型，不信文件名，也不收客户端说的类型。内容存在数据库的
//! `attachments` 表里；发消息时在 `send` 的 `attachments` 里带上 id，消息里只记引用。
//! PDF 和 Word（docx）上传时转成文字一起存下（D-56，`attachment_text.rs`），转不出字也照样存。

use base64::Engine as _;
use ip_core::{Attachment, AttachmentId, now_ms};
use sha2::{Digest, Sha256};

use crate::App;
use crate::protocol::{AttachmentData, DeletedAttachment};

/// 一个附件最大多少字节。
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// 一条消息最多带几个附件。
pub const MAX_PER_MESSAGE: usize = 8;
/// 文件名最多留多少个字。
const MAX_NAME_CHARS: usize = 120;

/// 存一个附件，回复它的说明。
pub async fn upload(app: &App, name: &str, data_base64: &str, by: &str) -> Result<Attachment, String> {
    // 先按 base64 的长度挡掉太大的，不用解出来再看。
    if data_base64.len() > MAX_BYTES.div_ceil(3) * 4 + 4 {
        return Err(too_big());
    }
    let data = base64::engine::general_purpose::STANDARD
        .decode(data_base64.trim())
        .map_err(|e| format!("附件内容不是合法的 base64：{e}"))?;
    if data.len() > MAX_BYTES {
        return Err(too_big());
    }
    if data.is_empty() {
        return Err("附件是空的".into());
    }
    let name = clean_name(name);
    let attachment = Attachment {
        id: AttachmentId::new(),
        mime: sniff(&name, &data).to_string(),
        name,
        bytes: data.len() as u64,
    };
    let sha256 = hex(&Sha256::digest(&data));
    let text = crate::attachment_text::to_text(&attachment.mime, &data).await;
    app.runtime
        .store()
        .put_attachment_with_text(attachment.clone(), sha256, data, text, by, now_ms())
        .await
        .map_err(|e| e.to_string())?;
    Ok(attachment)
}

/// 读一个附件的说明和内容（App 显示图片、存到本机用）。
pub async fn read(app: &App, id: &AttachmentId) -> Result<AttachmentData, String> {
    let mut found = app
        .runtime
        .store()
        .attachment_data(std::slice::from_ref(id))
        .await
        .map_err(|e| e.to_string())?;
    let Some((attachment, data)) = found.remove(id) else {
        return Err(missing(app, id).await);
    };
    Ok(AttachmentData {
        attachment,
        data_base64: base64::engine::general_purpose::STANDARD.encode(data),
    })
}

/// 发消息时带的附件 id 换成说明；有一个找不到就整条不发。同一个 id 只算一次。
pub async fn resolve(app: &App, ids: Vec<AttachmentId>) -> Result<Vec<Attachment>, String> {
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<AttachmentId> = ids.into_iter().filter(|id| seen.insert(id.clone())).collect();
    if ids.len() > MAX_PER_MESSAGE {
        return Err(format!("一条消息最多带 {MAX_PER_MESSAGE} 个附件"));
    }
    let store = app.runtime.store();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(attachment) = store.attachment(&id).await.map_err(|e| e.to_string())? else {
            return Err(match missing(app, &id).await {
                e if e.contains("已删除") => format!("{e}，不能再发"),
                _ => format!("找不到附件 {id}，先用 upload_attachment 上传"),
            });
        };
        out.push(attachment);
    }
    Ok(out)
}

/// 删掉一个附件（D-61）：存储里只留说明，再删员工工作目录里放进去的副本，推 `attachment_deleted`。
pub async fn delete(app: &App, id: &AttachmentId, by: &str) -> Result<DeletedAttachment, String> {
    let attachment = app
        .runtime
        .store()
        .delete_attachment(id, by, ip_core::now_ms())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("找不到附件 {id}"))?;
    let copies = app.runtime.remove_attachment_copies(id).await;
    tracing::info!(attachment = %id, by, copies, "删掉了附件");
    app.runtime.publish(ip_runtime::RuntimeEvent::AttachmentDeleted {
        attachment_id: id.clone(),
    });
    Ok(DeletedAttachment {
        attachment,
        workspace_copies: u32::try_from(copies).unwrap_or(u32::MAX),
    })
}

/// 取不到的附件说清楚是删掉了（D-61）还是根本没有。
async fn missing(app: &App, id: &AttachmentId) -> String {
    match app.runtime.store().deleted_attachments(std::slice::from_ref(id)).await {
        Ok(deleted) if deleted.contains(id) => format!("附件 {id} 已删除"),
        _ => format!("找不到附件 {id}"),
    }
}

fn too_big() -> String {
    format!("附件太大，最大 {} MiB", MAX_BYTES / 1024 / 1024)
}

/// 只留文件名本身：去掉路径和控制字符，太长的截短；什么都不剩时叫“附件”。
pub fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "附件".into()
    } else {
        cleaned
    }
}

/// 按内容认类型：常见图片和 PDF 看文件头；是 UTF-8、没有 NUL 的当文字，扩展名只用来细分文字的种类。
pub fn sniff(name: &str, data: &[u8]) -> &'static str {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return "image/webp";
    }
    if data.starts_with(b"%PDF-") {
        return ip_core::MIME_PDF;
    }
    // Word（docx）是 zip 包，里面有 word/document.xml（D-56）。
    if crate::attachment_text::looks_like_docx(data) {
        return ip_core::MIME_DOCX;
    }
    if !data.contains(&0) && std::str::from_utf8(data).is_ok() {
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        return match ext.as_str() {
            "md" | "markdown" => "text/markdown",
            "csv" => "text/csv",
            "json" => "application/json",
            _ => "text/plain",
        };
    }
    "application/octet-stream"
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_paths_and_control_characters() {
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("C:\\Users\\张三\\报告.md"), "报告.md");
        assert_eq!(clean_name("a\u{0}b\nc.txt"), "abc.txt");
        assert_eq!(clean_name("  "), "附件");
        assert_eq!(clean_name(".."), "附件");
        assert_eq!(clean_name(&"长".repeat(500)).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn types_come_from_the_content_not_the_name() {
        assert_eq!(sniff("x.txt", b"\x89PNG\r\n\x1a\nrest"), "image/png");
        assert_eq!(sniff("x.png", &[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(sniff("x", b"GIF89a..."), "image/gif");
        assert_eq!(sniff("x", b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(sniff("x.png", b"%PDF-1.7"), "application/pdf");
        assert_eq!(sniff("notes.MD", "# 标题".as_bytes()), "text/markdown");
        assert_eq!(sniff("a.csv", b"a,b\n1,2"), "text/csv");
        assert_eq!(sniff("a.json", b"{}"), "application/json");
        assert_eq!(sniff("fake.png", b"just text"), "text/plain");
        assert_eq!(sniff("a.txt", b"a\0b"), "application/octet-stream");
        assert_eq!(sniff("a.txt", &[0xC3, 0x28]), "application/octet-stream");
        assert_eq!(
            sniff("x.zip", b"PK\x03\x04....word/document.xml...."),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        );
        assert_eq!(
            sniff("x.docx", b"PK\x03\x04\x14\x00 just a zip"),
            "application/octet-stream"
        );
    }
}
