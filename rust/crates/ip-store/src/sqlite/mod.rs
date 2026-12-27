//! SQLite 后端（桌面版用，`docs/ip/desktop.md` 8.1）：一个文件，一个写线程，几条只读连接，WAL 模式。
//!
//! rusqlite 是同步的：写在专用线程里做（`writer.rs`），读放到 tokio 的阻塞线程池里做，都不占异步线程。
//! 查询都不靠统计信息选索引，所以不用 `ANALYZE`；`tests.rs` 盯着几条热路径走的索引。

pub mod file;
mod reader;
mod schema;
#[cfg(test)]
mod tests;
mod writer;

use std::path::Path;

pub(crate) use reader::Reader;
pub use schema::SCHEMA_VERSION;

use crate::writer::Handle;
use crate::{Guard, Result, StoreError};

/// 打开（没有时新建）一个库：跑完迁移，启动写线程。
pub(crate) async fn open(path: &Path, guard: Option<Guard>) -> Result<(Reader, Handle)> {
    let owned = path.to_path_buf();
    let conn = tokio::task::spawn_blocking(move || schema::open_writer(&owned))
        .await
        .map_err(|_| StoreError::Closed)??;
    let writer = writer::spawn(conn, guard.clone())?;
    Ok((Reader::new(path, guard), writer))
}
