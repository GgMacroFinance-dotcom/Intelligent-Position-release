//! 人发的附件放进员工的工作目录（`docs/ip/m2-spec.md` D-58，桌面外壳后端适配清单第 6 项第二步）。
//!
//! 有工作目录的员工（有工具箱的，外部引擎也是）每一轮开始时，把对话里（最近一次摘要之后）人发的附件
//! 写进 `<工作目录>/attachments/<附件 id>/<文件名>`，已经在了就不再写。员工的工具、外部引擎都能打开它们；
//! 给模型的消息里写上路径。
//!
//! 工作目录员工自己能改：他可以把 `attachments` 换成指到别处的符号链接，主机照着写就写到工作目录外面去了。
//! 所以写之前核对：从工作目录往下的每一层都不能是符号链接，目标目录解析后还在工作目录里；先写临时文件再改名，
//! 改名不跟着目标处的符号链接走。

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use ip_core::{Attachment, AttachmentId};

/// 工作目录里放附件的目录。
pub const DIR: &str = "attachments";

/// 附件在工作目录里的相对路径：`attachments/<附件 id>/<文件名>`。文件名再清理一遍（上传时已经清理过），
/// 只留一层，去掉路径分隔符和控制字符，空的或只有点的叫“附件”。
pub fn relative_path(a: &Attachment) -> PathBuf {
    Path::new(DIR).join(safe_part(a.id.as_str())).join(safe_part(&a.name))
}

fn safe_part(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != '\\')
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
        "附件".into()
    } else {
        cleaned
    }
}

/// 把这些附件放进工作目录，回附件 id → 相对路径（用 `/` 分隔，给模型看）。已经在了（大小一样）的不再写；
/// 内容从 `fetch` 取，只取还没放进去的。放不进去的（路径不安全、写失败、取不到）不在结果里，只记日志。
pub async fn place<F, Fut>(workspace: &Path, attachments: &[Attachment], fetch: F) -> HashMap<AttachmentId, String>
where
    F: FnOnce(Vec<AttachmentId>) -> Fut,
    Fut: std::future::Future<Output = HashMap<AttachmentId, Vec<u8>>>,
{
    let mut placed = HashMap::new();
    let mut missing: Vec<&Attachment> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for a in attachments {
        if !seen.insert(a.id.clone()) {
            continue;
        }
        let rel = relative_path(a);
        match tokio::fs::symlink_metadata(workspace.join(&rel)).await {
            Ok(meta) if meta.is_file() && meta.len() == a.bytes => {
                placed.insert(a.id.clone(), shown(&rel));
            }
            _ => missing.push(a),
        }
    }
    if missing.is_empty() {
        return placed;
    }
    let data = fetch(missing.iter().map(|a| a.id.clone()).collect()).await;
    for a in missing {
        let Some(bytes) = data.get(&a.id) else {
            continue;
        };
        let rel = relative_path(a);
        match write_inside(workspace, &rel, bytes).await {
            Ok(()) => {
                placed.insert(a.id.clone(), shown(&rel));
            }
            Err(e) => tracing::warn!(attachment = %a.id, path = %rel.display(), error = %e, "附件没放进工作目录"),
        }
    }
    placed
}

fn shown(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// 在工作目录里写一个文件：每一层目录不能是符号链接，解析后还在工作目录里；先写临时文件再改名。
async fn write_inside(workspace: &Path, rel: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let refuse = |why: &str| std::io::Error::new(std::io::ErrorKind::PermissionDenied, why.to_string());
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(refuse("路径里有 .. 或根目录"));
    }
    let root = tokio::fs::canonicalize(workspace).await?;
    let Some(parent) = rel.parent() else {
        return Err(refuse("没有文件名"));
    };
    // 一层一层建目录，碰到符号链接就停。
    let mut dir = root.clone();
    for part in parent.components() {
        dir.push(part);
        match tokio::fs::symlink_metadata(&dir).await {
            Ok(meta) if meta.file_type().is_symlink() => return Err(refuse("路径里有符号链接")),
            Ok(meta) if !meta.is_dir() => return Err(refuse("路径上有同名的文件")),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => tokio::fs::create_dir(&dir).await?,
            Err(e) => return Err(e),
        }
    }
    if !tokio::fs::canonicalize(&dir).await?.starts_with(&root) {
        return Err(refuse("目录解析后不在工作目录里"));
    }
    let name = rel.file_name().ok_or_else(|| refuse("没有文件名"))?;
    let tmp = dir.join(format!(".{}.part", uuid_like()));
    tokio::fs::write(&tmp, bytes).await?;
    let target = dir.join(name);
    if let Err(e) = tokio::fs::rename(&tmp, &target).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    Ok(())
}

/// 删掉工作目录里放进去的这个附件（D-61）：整个 `attachments/<附件 id>/` 目录。回有没有删到东西。
/// 和放的时候一样不跟着符号链接走：`attachments` 或 `<附件 id>` 是符号链接时只删链接本身（`<附件 id>`）或不碰
/// （`attachments`，主机不会往那种地方放东西）。
pub async fn remove(workspace: &Path, id: &AttachmentId) -> std::io::Result<bool> {
    let root = match tokio::fs::canonicalize(workspace).await {
        Ok(root) => root,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let dir = root.join(DIR);
    match tokio::fs::symlink_metadata(&dir).await {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    let target = dir.join(safe_part(id.as_str()));
    match tokio::fs::symlink_metadata(&target).await {
        // 符号链接只删链接，不删它指着的东西。
        Ok(meta) if meta.file_type().is_symlink() || meta.is_file() => tokio::fs::remove_file(&target).await?,
        // remove_dir_all 不跟着里面的符号链接走。
        Ok(_) => tokio::fs::remove_dir_all(&target).await?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    Ok(true)
}

/// 临时文件名用的随机后缀。
fn uuid_like() -> String {
    format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(id: &str, name: &str, bytes: u64) -> Attachment {
        Attachment {
            id: id.into(),
            name: name.into(),
            mime: "text/plain".into(),
            bytes,
        }
    }

    #[test]
    fn paths_keep_one_level_and_a_clean_name() {
        assert_eq!(
            relative_path(&att("a1", "季报.pdf", 1)),
            Path::new("attachments/a1/季报.pdf")
        );
        assert_eq!(
            relative_path(&att("a1", "../../etc/passwd", 1)),
            Path::new("attachments/a1/....etcpasswd")
        );
        assert_eq!(relative_path(&att("a1", "..", 1)), Path::new("attachments/a1/附件"));
        assert_eq!(relative_path(&att("../x", "a\nb", 1)), Path::new("attachments/..x/ab"));
    }

    #[tokio::test]
    async fn files_are_written_once_and_fetched_only_when_missing() {
        let ws = tempfile::tempdir().unwrap();
        let a = att("a1", "要点.md", 6);
        let fetch_all = |ids: Vec<AttachmentId>| async move {
            ids.into_iter().map(|id| (id, "要点".as_bytes().to_vec())).collect()
        };
        let placed = place(ws.path(), &[a.clone(), a.clone()], fetch_all).await;
        assert_eq!(placed[&a.id], "attachments/a1/要点.md");
        assert_eq!(
            std::fs::read(ws.path().join("attachments/a1/要点.md")).unwrap(),
            "要点".as_bytes()
        );
        // 第二次：已经在了，不再取。
        let placed = place(
            ws.path(),
            std::slice::from_ref(&a),
            |ids: Vec<AttachmentId>| async move {
                assert!(ids.is_empty(), "不该再取：{ids:?}");
                HashMap::new()
            },
        )
        .await;
        assert_eq!(placed.len(), 1);
        // 取不到内容的不在结果里。
        let b = att("b1", "丢了.txt", 3);
        let placed = place(ws.path(), &[b], |_| async { HashMap::new() }).await;
        assert!(placed.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symlinks_inside_the_workspace_do_not_lead_writes_outside() {
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        // 员工把 attachments 换成了指到外面的符号链接。
        std::os::unix::fs::symlink(outside.path(), ws.path().join("attachments")).unwrap();
        let a = att("a1", "x.txt", 1);
        let placed = place(ws.path(), &[a], |ids: Vec<AttachmentId>| async move {
            ids.into_iter().map(|id| (id, b"x".to_vec())).collect()
        })
        .await;
        assert!(placed.is_empty(), "不写");
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0, "外面什么都没多");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlinked_target_file_is_replaced_not_followed() {
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim.txt");
        std::fs::write(&victim, b"keep").unwrap();
        std::fs::create_dir_all(ws.path().join("attachments/a1")).unwrap();
        std::os::unix::fs::symlink(&victim, ws.path().join("attachments/a1/x.txt")).unwrap();
        let a = att("a1", "x.txt", 3);
        let placed = place(ws.path(), &[a], |ids: Vec<AttachmentId>| async move {
            ids.into_iter().map(|id| (id, b"new".to_vec())).collect()
        })
        .await;
        assert_eq!(placed.len(), 1);
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep", "外面的文件没被改");
        let target = ws.path().join("attachments/a1/x.txt");
        assert!(!std::fs::symlink_metadata(&target).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
    }

    #[tokio::test]
    async fn removing_a_copy_deletes_its_directory_and_nothing_else() {
        let ws = tempfile::tempdir().unwrap();
        let fetch = |ids: Vec<AttachmentId>| async move { ids.into_iter().map(|id| (id, b"x".to_vec())).collect() };
        place(ws.path(), &[att("a1", "x.txt", 1), att("a2", "y.txt", 1)], fetch).await;
        assert!(remove(ws.path(), &"a1".into()).await.unwrap());
        assert!(!ws.path().join("attachments/a1").exists());
        assert!(ws.path().join("attachments/a2/y.txt").is_file(), "别的附件不动");
        // 没有这个副本、没有 attachments 目录、工作目录不在了：都只是没删到。
        assert!(!remove(ws.path(), &"a1".into()).await.unwrap());
        let empty = tempfile::tempdir().unwrap();
        assert!(!remove(empty.path(), &"a1".into()).await.unwrap());
        assert!(!remove(&empty.path().join("gone"), &"a1".into()).await.unwrap());
        // 清理过的 id：不会删到 attachments 外面。
        assert!(!remove(ws.path(), &"..".into()).await.unwrap());
        assert!(ws.path().join("attachments/a2/y.txt").is_file());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn removing_follows_no_symlinks() {
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("keep.txt"), b"keep").unwrap();
        // <附件 id> 是指到外面的符号链接：只删链接。
        std::fs::create_dir_all(ws.path().join("attachments")).unwrap();
        std::os::unix::fs::symlink(outside.path(), ws.path().join("attachments/a1")).unwrap();
        assert!(remove(ws.path(), &"a1".into()).await.unwrap());
        assert!(std::fs::symlink_metadata(ws.path().join("attachments/a1")).is_err());
        assert!(outside.path().join("keep.txt").is_file(), "外面的东西不动");
        // attachments 是指到外面的符号链接：不碰。
        let ws2 = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(outside.path().join("a1")).unwrap();
        std::os::unix::fs::symlink(outside.path(), ws2.path().join("attachments")).unwrap();
        assert!(!remove(ws2.path(), &"a1".into()).await.unwrap());
        assert!(outside.path().join("a1").is_dir());
    }
}
