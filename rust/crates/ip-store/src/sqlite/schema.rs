//! 打开连接和建表。表结构写在 `migrations/sqlite/` 下按编号排的 SQL 文件里，编译进二进制。

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior};

use crate::{Result, StoreError};

/// 按编号排好的迁移，编号从 1 起连着。已经发布的文件不要改，加新文件。
/// 和 PostgreSQL 的迁移各编各的号；改表结构时两边都要加。
pub(super) const MIGRATIONS: &[(i64, &str)] = &[(1, include_str!("../../migrations/sqlite/0001_init.sql"))];

/// 这个程序认到第几版表结构。
pub const SCHEMA_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

/// 另一个进程（如 `ip context`）正在写时，最多等这么久。
pub(super) const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
/// 每条连接缓存多少条预编译语句。写线程一共约 50 条。
const STATEMENT_CACHE: usize = 64;

/// 打开写连接并跑完迁移。
pub(super) fn open_writer(path: &Path) -> Result<Connection> {
    let mut conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    prepare(&conn)?;
    // 先看版本再动别的：更新版本的程序建的库，一个字节都不改。
    check_version(&conn)?;
    enable_wal(&conn)?;
    // FULL：提交返回时已经落盘，断电也不丢，和 PostgreSQL 的默认一样。同时到达的写合并成一次落盘。
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// 打开一条只读连接。写连接还开着时才能用。
pub(super) fn open_reader(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    prepare(&conn)?;
    Ok(conn)
}

fn prepare(conn: &Connection) -> Result<()> {
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
    Ok(())
}

/// 换成 WAL 模式。两个进程同时第一次打开时，SQLite 为了避免死锁会不等 `busy_timeout` 直接报忙，所以自己重试。
fn enable_wal(conn: &Connection) -> Result<()> {
    let started = std::time::Instant::now();
    loop {
        match conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0)) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => return Ok(()),
            Ok(mode) => {
                return Err(StoreError::Config(format!(
                    "数据库换不成 WAL 模式（现在是 {mode}），数据目录要在本机磁盘上"
                )));
            }
            Err(error)
                if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) && started.elapsed() < BUSY_TIMEOUT =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// 现在的表结构是第几版，记在 `user_version` 里；0 是还没建表。
fn check_version(conn: &Connection) -> Result<i64> {
    let found: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let known = SCHEMA_VERSION;
    if found > known {
        return Err(StoreError::SchemaTooNew { found, known });
    }
    if found == 0 {
        // 有表却没有版本号：不是这个程序建的，或者是 2026-11 之前 SQLite 版的 ip.db。
        let tables: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_schema", [], |row| row.get(0))?;
        if tables > 0 {
            return Err(StoreError::Config(
                "这个文件已经有别的表，不是桌面版建的数据库，不动它".into(),
            ));
        }
    }
    Ok(found)
}

/// 执行没跑过的迁移，全部在一个事务里。几个进程同时打开时只有一个在跑，其余等它跑完。
fn migrate(conn: &mut Connection) -> Result<()> {
    let transaction = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let done = check_version(&transaction)?;
    for (version, sql) in MIGRATIONS.iter().filter(|(version, _)| *version > done) {
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", version)?;
        tracing::info!(version, "数据库迁移完成");
    }
    transaction.commit()?;
    Ok(())
}
