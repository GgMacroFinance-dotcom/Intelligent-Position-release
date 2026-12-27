//! 只和 SQLite 有关的测试；两种后端都要过的在 `crate::tests`。

use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ip_core::{Author, Message, ThreadId};
use rusqlite::Connection;
use tokio::sync::oneshot;

use super::{reader, schema, writer};
use crate::testing::{Backend, TestDb};
use crate::writer::Op;
use crate::{Reads, Store, StoreError};

fn text(thread: &str, at_ms: i64, body: &str) -> Message {
    let mut message = Message::text(ThreadId::from(thread), Author::human("张三"), body);
    message.at_ms = at_ms;
    message
}

fn sqlite(store: &Store) -> &super::Reader {
    match &store.inner.reads {
        Reads::Sqlite(reader) => reader,
        Reads::Postgres(_) => panic!("不是 SQLite"),
    }
}

#[tokio::test]
async fn opening_from_two_places_migrates_once() {
    let db = TestDb::on(Backend::Sqlite);
    let stores: Vec<_> = (0..8)
        .map(|_| {
            let path = db.sqlite_path();
            tokio::spawn(async move { Store::open_sqlite(path).await })
        })
        .collect();
    for (i, store) in stores.into_iter().enumerate() {
        let store = store.await.unwrap().unwrap();
        store.append_message(text("t", i as i64, "你好")).await.unwrap();
    }
    let store = db.open().await;
    assert_eq!(store.last_seq().await.unwrap(), 8);
    let (version, mode, tables): (i64, String, i64) = sqlite(&store)
        .read(|c| {
            Ok((
                c.pragma_query_value(None, "user_version", |r| r.get(0))?,
                c.pragma_query_value(None, "journal_mode", |r| r.get(0))?,
                c.query_row("SELECT COUNT(*) FROM sqlite_schema WHERE name = 'events'", [], |r| {
                    r.get(0)
                })?,
            ))
        })
        .await
        .unwrap();
    assert_eq!(
        (version, mode.as_str(), tables),
        (schema::MIGRATIONS.len() as i64, "wal", 1)
    );
}

/// 更新版本的程序建的库、别的程序的库：拒绝，而且一个字节都不改。
#[tokio::test]
async fn refuses_newer_and_foreign_files_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let newer = dir.path().join("newer.db");
    drop(Store::open_sqlite(&newer).await.unwrap());
    let conn = Connection::open(&newer).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    // 写线程关连接要一小会儿；它没关完时换不了日志模式，SQLite 也不等，所以自己重试。
    let started = Instant::now();
    while let Err(error) = conn.pragma_update(None, "journal_mode", "DELETE") {
        assert!(started.elapsed() < Duration::from_secs(5), "{error}");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(conn);
    let old = dir.path().join("old.db");
    Connection::open(&old)
        .unwrap()
        .execute_batch(include_str!("../../tests/fixtures/sqlite-schema.sql"))
        .unwrap();

    let before = (std::fs::read(&newer).unwrap(), std::fs::read(&old).unwrap());
    assert!(matches!(
        Store::open_sqlite(&newer).await,
        Err(StoreError::SchemaTooNew { found: 99, .. })
    ));
    assert!(matches!(Store::open_sqlite(&old).await, Err(StoreError::Config(_))));
    assert!(before == (std::fs::read(&newer).unwrap(), std::fs::read(&old).unwrap()));

    let missing = dir.path().join("没有这个目录").join("ip.db");
    assert!(matches!(Store::open_sqlite(&missing).await, Err(StoreError::Sqlite(_))));
}

/// 两边同时写同一个文件（像服务开着时跑 `ip context`），读事件日志的按 seq 往后读，不漏不乱。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn events_commit_in_seq_order_across_writers() {
    const EACH: i64 = 300;
    let db = TestDb::on(Backend::Sqlite);
    let (a, b) = (db.open().await, db.open().await);
    let writers: Vec<_> = [a.clone(), b]
        .into_iter()
        .enumerate()
        .map(|(w, store)| {
            tokio::spawn(async move {
                for i in 0..EACH {
                    store.append_message(text(&format!("w{w}"), i, "并发写")).await.unwrap();
                }
            })
        })
        .collect();
    let mut seen = Vec::new();
    loop {
        // 先看写完没有再读：写完以后还读不到新的，就是全部了。
        let done = writers.iter().all(|w| w.is_finished());
        let after = seen.last().copied().unwrap_or(0);
        let events = a.events_after(after, 50).await.unwrap();
        if done && events.is_empty() {
            break;
        }
        seen.extend(events.iter().map(|e| e.seq));
    }
    for w in writers {
        w.await.unwrap();
    }
    assert_eq!(seen, (1..=2 * EACH).collect::<Vec<_>>(), "游标读法不漏事件");
}

fn append(message: Message) -> (Op, oneshot::Receiver<crate::Result<i64>>) {
    let (reply, receive) = oneshot::channel();
    (Op::AppendMessage { message, reply }, receive)
}

/// 磁盘写满时 SQLite 自己回滚整个事务：这一批全部报错（包括先做成的），腾出空间后下一批照常。
#[test]
fn a_full_disk_fails_the_whole_batch_and_the_writer_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let conn = schema::open_writer(&dir.path().join("ip.db")).unwrap();
    let pages: i64 = conn.pragma_query_value(None, "page_count", |r| r.get(0)).unwrap();
    conn.pragma_update_and_check(None, "max_page_count", pages + 20, |_| Ok(()))
        .unwrap();
    let (first, mut first_reply) = append(text("t", 1, "先做成的"));
    let (big, mut big_reply) = append(text("t", 2, &"很长的正文".repeat(50_000)));
    let (last, mut last_reply) = append(text("t", 3, "后面的"));
    writer::run_batch(&conn, vec![first, big, last]);
    for reply in [&mut first_reply, &mut big_reply, &mut last_reply] {
        let result = reply.try_recv().unwrap();
        assert!(matches!(result, Err(StoreError::Batch(_))), "{result:?}");
    }
    conn.pragma_update_and_check(None, "max_page_count", 1_000_000, |_| Ok(()))
        .unwrap();
    let (again, mut again_reply) = append(text("t", 4, "腾出空间了"));
    writer::run_batch(&conn, vec![again]);
    assert_eq!(again_reply.try_recv().unwrap().unwrap(), 1, "前一批没留下事件");
}

/// 另一个写连接放开锁马上又抢，也要轮得到这边写。SQLite 自带的 `busy_timeout` 在这里会一直等到超时。
#[test]
fn a_busy_neighbour_does_not_starve_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ip.db");
    let conn = schema::open_writer(&path).unwrap();
    let (locked, stop) = (Barrier::new(2), AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let other = schema::open_writer(&path).unwrap();
            other.execute_batch("BEGIN IMMEDIATE").unwrap();
            locked.wait();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(12));
                other.execute_batch("COMMIT").unwrap();
                // 两次事务之间只空这么一小会儿，和连着写时差不多。
                let released = Instant::now();
                while released.elapsed() < Duration::from_micros(200) {
                    std::hint::spin_loop();
                }
                other.execute_batch("BEGIN IMMEDIATE").unwrap();
            }
        });
        locked.wait();
        let results: Vec<_> = (0..20)
            .map(|i| {
                let (op, mut reply) = append(text("t", i, "轮到我了"));
                writer::run_batch(&conn, vec![op]);
                // 让那边把锁抢回去，下一次又要从头等。
                std::thread::sleep(Duration::from_millis(5));
                reply.try_recv().unwrap()
            })
            .collect();
        // 先让那边停下再断言，否则失败时会一直等那个线程。
        stop.store(true, Ordering::Relaxed);
        assert!(results.iter().all(Result::is_ok), "{results:?}");
    });
}

/// 别的进程一直占着写锁：等够时间后报错，不会一直挂着，放开以后照常。
#[test]
fn a_locked_database_fails_the_batch_and_the_writer_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ip.db");
    let mut conn = schema::open_writer(&path).unwrap();
    conn.busy_handler(Some(schema::wait_for_lock(Duration::from_millis(20))))
        .unwrap();
    let other = Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (blocked, mut reply) = append(text("t", 1, "等不到锁"));
    writer::run_batch(&conn, vec![blocked]);
    assert!(matches!(reply.try_recv().unwrap(), Err(StoreError::Batch(_))));
    other.execute_batch("COMMIT").unwrap();
    let (ok, mut reply) = append(text("t", 2, "放开了"));
    writer::run_batch(&conn, vec![ok]);
    assert!(reply.try_recv().unwrap().is_ok());
}

/// 更正按编号删；编号重用的话，拿着旧编号会删到新的那条。
#[tokio::test]
async fn memory_note_ids_are_never_reused() {
    let store = TestDb::on(Backend::Sqlite).open().await;
    let role = "macro".into();
    let first = store.add_memory_note(&role, None, "一", 1).await.unwrap();
    store.delete_memory_notes(&role, Some(first)).await.unwrap();
    let second = store.add_memory_note(&role, None, "二", 2).await.unwrap();
    assert!(second > first);
}

/// 热路径都走索引，不扫全表、不另外排序；库里没有统计信息时也一样。
#[tokio::test]
async fn hot_queries_use_indexes() {
    let store = TestDb::on(Backend::Sqlite).open().await;
    for (sql, index) in [
        (reader::TASK_BY_THREAD_SQL, "tasks_by_thread"),
        (reader::TASKS_FROM_THREAD_SQL, "tasks_by_origin_thread"),
        (reader::THREAD_MESSAGES_SQL, "messages_by_thread"),
        (reader::THREADS_WHERE_SQL, "tasks_by_thread"),
        (reader::THREADS_WHERE_SQL, "threads_by_time"),
        (reader::SEARCH_SQL, "SEARCH m USING INTEGER PRIMARY KEY"),
        (reader::TURN_COST_SQL, "turns_by_time"),
        (reader::TURN_TOTALS_SQL, "turns_by_thread"),
        (reader::DONE_TASKS_SQL, "tasks_by_status"),
        (reader::QUESTION_TIMES_SQL, "approvals_by_subject_thread"),
    ] {
        let plan = sqlite(&store)
            .read(move |c| {
                let mut statement = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
                let count = statement.parameter_count();
                let rows = statement
                    .query_map(rusqlite::params_from_iter(vec!["1"; count]), |r| r.get::<_, String>(3))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows.join("\n"))
            })
            .await
            .unwrap();
        assert!(plan.contains(index), "{sql}\n没走 {index}：\n{plan}");
        for table in ["tasks", "messages", "turns", "approvals"] {
            assert!(!plan.contains(&format!("SCAN {table}\n")), "{sql}\n扫了全表：\n{plan}");
        }
    }
}

/// 两边的表和列一样。给 PostgreSQL 加了迁移却忘了 SQLite（或反过来）时在这里失败。
#[tokio::test]
async fn tables_and_columns_match_postgres() {
    let pg = TestDb::on(Backend::Postgres).open().await;
    let Reads::Postgres(pg) = &pg.inner.reads else {
        unreachable!()
    };
    let mut expected: Vec<(String, String)> = pg
        .reader()
        .await
        .unwrap()
        .query(
            "SELECT table_name::text, column_name::text FROM information_schema.columns
             WHERE table_schema = current_schema() AND table_name <> 'schema_migrations'",
            &[],
        )
        .await
        .unwrap()
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        // 全文索引在 SQLite 上是单独的 messages_fts 表。
        .filter(|(table, column): &(String, String)| (table.as_str(), column.as_str()) != ("messages", "search"))
        .collect();
    expected.sort();

    let store = TestDb::on(Backend::Sqlite).open().await;
    // pragma_table_info 不列生成列，正好：那是 SQLite 这边代替表达式索引用的。
    let mut actual: Vec<(String, String)> = sqlite(&store)
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT t.name, c.name FROM sqlite_schema t, pragma_table_info(t.name) c
                 WHERE t.type = 'table' AND t.name NOT LIKE 'messages\\_fts%' ESCAPE '\\'
                   AND t.name NOT LIKE 'sqlite\\_%' ESCAPE '\\'",
            )?;
            let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
        .unwrap();
    actual.sort();
    assert_eq!(actual, expected);
}
