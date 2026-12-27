//! 不打开成 [`crate::Store`]，只看和拷一个 SQLite 文件：迁移前的检查和备份用（`docs/ip/desktop.md` 4.3）。
//! 不认表结构，`tcms.db` 也用它。都是同步的，异步里调要放进阻塞线程。

use std::path::Path;
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};

use crate::{Result, StoreError};

/// 每拷这么多页让一次，别的连接可以接着写。
const PAGES_PER_STEP: i32 = 2048;

/// 文件里记的表结构是第几版（`user_version`）；0 是还没建表，没有这个文件时是 `None`。不改文件内容。
pub fn schema_version(path: &Path) -> Result<Option<i64>> {
    if !exists(path)? {
        return Ok(None);
    }
    let conn = open_read_only(path)?;
    Ok(Some(conn.pragma_query_value(None, "user_version", |row| row.get(0))?))
}

/// 用 SQLite 的备份接口把 `from` 拷成一个新文件 `to`，`from` 正在用也行，拷出来的是某一刻完整的样子。
/// `to` 已经在时不覆盖，回错误。
pub fn backup(from: &Path, to: &Path) -> Result<()> {
    if exists(to)? {
        return Err(StoreError::Conflict(format!("备份 {} 已经在了，不覆盖", to.display())));
    }
    let source = open_read_only(from)?;
    let mut target = Connection::open(to)?;
    Backup::new(&source, &mut target)?.run_to_completion(PAGES_PER_STEP, Duration::ZERO, None)?;
    target.close().map_err(|(_, e)| e)?;
    Ok(())
}

fn exists(path: &Path) -> Result<bool> {
    path.try_exists()
        .map_err(|e| StoreError::Config(format!("看不了 {}：{e}", path.display())))
}

fn open_read_only(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(super::schema::BUSY_TIMEOUT)?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn backs_up_a_database_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let (db, copy) = (dir.path().join("ip.db"), dir.path().join("copy.db"));
        assert_eq!(schema_version(&db).unwrap(), None);
        let store = crate::Store::open_sqlite(&db).await.unwrap();
        store
            .put_setting("k".to_string(), serde_json::json!("写在 WAL 里"))
            .await
            .unwrap();
        // 库还开着、内容还在 WAL 里，备份里也要有。
        backup(&db, &copy).unwrap();
        assert_eq!(schema_version(&copy).unwrap(), Some(crate::SQLITE_SCHEMA_VERSION));
        let copied = crate::Store::open_sqlite(&copy).await.unwrap();
        assert_eq!(
            copied.setting("k").await.unwrap(),
            Some(serde_json::json!("写在 WAL 里"))
        );
        assert!(matches!(backup(&db, &copy), Err(StoreError::Conflict(_))));
    }
}
