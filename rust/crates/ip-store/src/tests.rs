use ip_core::{Author, Message, ThreadId};

use super::*;
use crate::testing::{Backend, TestDb};

/// 每个用例对两种后端各生成一个测试：`tests::postgres::<用例>` 和 `tests::sqlite::<用例>`。
/// 新用例写成 `async fn 名字(backend: Backend)` 再加进清单；漏加的话编译器会报函数没人用。
macro_rules! both_backends {
    ($($name:ident),* $(,)?) => {
        mod postgres {
            $(#[tokio::test]
            async fn $name() {
                super::$name(super::Backend::Postgres).await;
            })*
        }
        mod sqlite {
            $(#[tokio::test]
            async fn $name() {
                super::$name(super::Backend::Sqlite).await;
            })*
        }
    };
}

both_backends! {
    finds_chinese_and_english_text,
    filters_by_thread,
    duplicate_id_fails_alone,
    concurrent_appends_are_batched_and_ordered,
    pages_a_thread_and_survives_reopen,
    lists_recent_threads_with_preview,
    tasks_upsert_and_filter,
    task_conditional_put_rejects_stale_versions,
    two_writers_reading_one_task_version_commit_once,
    approval_resolves_exactly_once,
    settings_overwrite_and_survive_reopen,
    settings_written_together_all_or_nothing,
    engine_sessions_upsert_without_events_and_survive_reopen,
    team_threads_upsert_without_events_and_survive_reopen,
    threads_remember_the_last_agent_who_replied,
    nul_characters_are_stored_as_replacement_characters,
    channel_bindings_claim_once_and_fill_in_the_agent,
    stashed_envelopes_survive_reopen_until_settled,
    channel_inbox_deliveries_and_cursors,
    thread_memories_upsert_per_role_and_survive_reopen,
    memory_notes_are_kept_per_role_until_applied,
    forgotten_thread_memories_keep_their_row_but_lose_their_content,
    turns_record_and_summarize,
    plans_upsert_keep_first_and_count_revisions,
    attachments_keep_their_bytes_and_messages_keep_only_the_reference,
    documents_keep_the_text_they_were_turned_into,
    deleted_attachments_keep_only_their_description,
}

/// 直接查 PostgreSQL 的表用。
fn pg(store: &Store) -> &crate::pg::Reader {
    match &store.inner.reads {
        Reads::Postgres(reader) => reader,
        Reads::Sqlite(_) => panic!("不是 PostgreSQL"),
    }
}

fn text(thread: &str, at_ms: i64, body: &str) -> Message {
    let mut message = Message::text(ThreadId::from(thread), Author::human("张三"), body);
    message.at_ms = at_ms;
    message
}

async fn finds_chinese_and_english_text(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    store
        .append_message(text("t1", 1, "请帮我整理一下本周的销售报表"))
        .await
        .unwrap();
    store
        .append_message(text("t1", 2, "客户张三的合同已经签好了"))
        .await
        .unwrap();
    store
        .append_message(text("t2", 3, "Please send the quarterly report"))
        .await
        .unwrap();

    let hits = |q: &'static str| {
        let store = store.clone();
        async move {
            store
                .search(q, None, 10)
                .await
                .unwrap()
                .into_iter()
                .map(|hit| hit.text)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(hits("销售报表").await, ["请帮我整理一下本周的销售报表"]);
    assert_eq!(hits("合同").await, ["客户张三的合同已经签好了"]);
    assert_eq!(hits("REPORT").await, ["Please send the quarterly report"]);
    assert_eq!(hits("合同 张三").await, ["客户张三的合同已经签好了"]);
    assert_eq!(hits("售").await, ["请帮我整理一下本周的销售报表"]);
    assert!(hits("报销").await.is_empty(), "不相邻的字不应命中");
    assert!(hits("，").await.is_empty());
}

async fn filters_by_thread(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    store.append_message(text("a", 1, "合同草稿")).await.unwrap();
    store.append_message(text("b", 2, "合同终稿")).await.unwrap();
    let hits = store.search("合同", Some(&ThreadId::from("b")), 10).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].thread_id.as_str(), "b");
}

async fn duplicate_id_fails_alone(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    let first = text("t", 1, "第一条");
    let mut copy = text("t", 2, "复制");
    copy.id = first.id.clone();
    let other = text("t", 3, "第三条");

    let (a, b, c) = tokio::join!(
        store.append_message(first),
        store.append_message(copy),
        store.append_message(other)
    );
    assert!(a.is_ok());
    assert!(matches!(b, Err(StoreError::DuplicateMessage(_))));
    assert!(c.is_ok());
    let messages = store.thread_messages(&"t".into(), None, 10).await.unwrap();
    assert_eq!(messages.len(), 2);
    // PostgreSQL 的自增序号回滚后不收回，seq 可能跳号；要看的是事件条数。
    let events = store.events_after(0, 100).await.unwrap();
    assert_eq!(events.len(), 2, "失败的写入不应留下事件");
}

#[tokio::test]
async fn thread_conflict_rolls_back_message_and_event_on_postgres() {
    let store = TestDb::on(Backend::Postgres).open().await;
    // 强制最后一步失败：同样是唯一约束冲突，但不能误报成消息 id 重复。
    pg(&store)
        .reader()
        .await
        .unwrap()
        .batch_execute("CREATE UNIQUE INDEX test_unique_preview ON threads (preview)")
        .await
        .unwrap();
    let first = store.append_message(text("a", 1, "重复预览")).await.unwrap();
    let (failed, next) = tokio::join!(
        store.append_message(text("b", 2, "重复预览")),
        store.append_message(text("c", 3, "正常写入"))
    );
    assert!(matches!(failed, Err(StoreError::Db(_))));
    let events = store.events_after(first, 10).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].seq, next.unwrap());
    assert!(store.thread_messages(&"b".into(), None, 10).await.unwrap().is_empty());
    assert_eq!(store.recent_threads(10).await.unwrap().len(), 2);
}

async fn concurrent_appends_are_batched_and_ordered(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    let tasks: Vec<_> = (0..1000)
        .map(|i| {
            let store = store.clone();
            tokio::spawn(async move { store.append_message(text("bulk", i, &format!("第{i}条消息"))).await })
        })
        .collect();
    let mut seqs = Vec::new();
    for task in tasks {
        seqs.push(task.await.unwrap().unwrap());
    }
    seqs.sort_unstable();
    seqs.dedup();
    assert_eq!(seqs.len(), 1000);
    assert_eq!(store.last_seq().await.unwrap(), 1000);
}

async fn pages_a_thread_and_survives_reopen(backend: Backend) {
    let db = TestDb::on(backend);
    {
        let store = db.open().await;
        for i in 1..=5 {
            store.append_message(text("t", i, &format!("消息{i}"))).await.unwrap();
        }
    }
    let store = db.open().await;
    let latest = store.thread_messages(&"t".into(), None, 2).await.unwrap();
    assert_eq!(latest.iter().map(|m| m.at_ms).collect::<Vec<_>>(), [4, 5]);
    let earlier = store.thread_messages(&"t".into(), Some(4), 2).await.unwrap();
    assert_eq!(earlier.iter().map(|m| m.at_ms).collect::<Vec<_>>(), [2, 3]);
}

async fn lists_recent_threads_with_preview(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    store.append_message(text("旧", 1, "第一条")).await.unwrap();
    let hello = text("新", 2, "你好");
    store.append_message(hello.clone()).await.unwrap();
    let long = "长".repeat(200);
    store.append_message(text("旧", 3, &long)).await.unwrap();
    let dup = store.append_message(hello).await;
    assert!(dup.is_err(), "重复 id 不应计数");

    let threads = store.recent_threads(10).await.unwrap();
    let ids: Vec<&str> = threads.iter().map(|t| t.thread_id.as_str()).collect();
    assert_eq!(ids, ["旧", "新"]);
    assert_eq!(threads[0].message_count, 2);
    assert_eq!(threads[0].preview.as_deref(), Some("长".repeat(80).as_str()));
    assert_eq!(threads[1].message_count, 1);
    assert_eq!(store.recent_threads(1).await.unwrap().len(), 1);
}

fn task(id: &str, status: ip_core::TaskStatus, updated: i64) -> ip_core::Task {
    ip_core::Task {
        id: id.into(),
        title: format!("任务{id}"),
        description: String::new(),
        status,
        role: None,
        assignee: None,
        thread_id: None,
        origin_thread_id: None,
        result: None,
        depth: 1,
        created_by: Author::System,
        created_at_ms: 1,
        updated_at_ms: updated,
        due_ms: None,
        blocked_since_ms: None,
        needs_approval: false,
    }
}

#[tokio::test]
async fn task_lookups_use_indexes() {
    let store = TestDb::on(Backend::Postgres).open().await;
    let with = |id: &str, thread: Option<&str>, origin: Option<&str>| ip_core::Task {
        thread_id: thread.map(ThreadId::from),
        origin_thread_id: origin.map(ThreadId::from),
        ..task(id, ip_core::TaskStatus::InProgress, 1)
    };
    store.put_task(with("b", Some("t-b"), Some("o1"))).await.unwrap();
    store.put_task(with("a", Some("t-a"), Some("o1"))).await.unwrap();
    store.put_task(with("c", Some("t-c"), Some("o2"))).await.unwrap();
    store.put_task(with("d", None, None)).await.unwrap();
    let found = store.task_by_thread(&"t-b".into()).await.unwrap().unwrap();
    assert_eq!(found.id.as_str(), "b");
    assert!(store.task_by_thread(&"没有".into()).await.unwrap().is_none());
    let ids = |tasks: Vec<ip_core::Task>| tasks.into_iter().map(|t| t.id.to_string()).collect::<Vec<_>>();
    assert_eq!(ids(store.tasks_from_thread(&"o1".into()).await.unwrap()), ["a", "b"]);
    assert_eq!(ids(store.tasks_from_thread(&"o2".into()).await.unwrap()), ["c"]);

    // 表达式索引只在查询的写法和建索引时一字不差才用得上：关掉顺序扫描，看规划器挑没挑这两条索引。
    let client = pg(&store).reader().await.unwrap();
    client.batch_execute("SET enable_seqscan = off").await.unwrap();
    for (sql, index) in [
        (crate::pg::TASK_BY_THREAD_SQL, "tasks_by_thread"),
        (crate::pg::TASKS_FROM_THREAD_SQL, "tasks_by_origin_thread"),
    ] {
        let plan: Vec<String> = client
            .query(&format!("EXPLAIN {sql}"), &[&"t-a"])
            .await
            .unwrap()
            .iter()
            .map(|row| row.get(0))
            .collect();
        let plan = plan.join("\n");
        assert!(plan.contains(index), "{sql} 没走 {index}：\n{plan}");
    }
    client.batch_execute("RESET enable_seqscan").await.unwrap();
}

async fn tasks_upsert_and_filter(backend: Backend) {
    use ip_core::TaskStatus::*;
    let store = TestDb::on(backend).open().await;
    store.put_task(task("a", Open, 1)).await.unwrap();
    store.put_task(task("b", InProgress, 2)).await.unwrap();
    store.put_task(task("a", Done, 3)).await.unwrap();
    let all = store.tasks(false, 10).await.unwrap();
    assert_eq!(all.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    let open = store.tasks(true, 10).await.unwrap();
    assert_eq!(open.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["b"]);
    assert_eq!(store.task(&"a".into()).await.unwrap().unwrap().status, Done);
    assert!(store.task(&"zz".into()).await.unwrap().is_none());
    assert_eq!(store.last_seq().await.unwrap(), 3, "每次变更一条事件");
}

/// 两个写入方都读完同一版本才允许提交，排除只靠并发调度碰运气的情况（#111 第 1 条）。
async fn two_writers_reading_one_task_version_commit_once(backend: Backend) {
    use ip_core::TaskStatus::{Cancelled, Done, Open};
    let store = TestDb::on(backend).open().await;
    store.put_task(task("a", Open, 1)).await.unwrap();
    let before = store.last_seq().await.unwrap();
    let barrier = tokio::sync::Barrier::new(2);
    let write = async |status| {
        let (mut current, version) = store.task_versioned(&"a".into()).await.unwrap().unwrap();
        assert_eq!(current.status, Open);
        current.status = status;
        barrier.wait().await;
        store.put_task_if(current, version).await.unwrap()
    };
    let (done, cancelled) = tokio::join!(write(Done), write(Cancelled));
    let (winner, seq) = match (done, cancelled) {
        (Some(seq), None) => (Done, seq),
        (None, Some(seq)) => (Cancelled, seq),
        _ => panic!("同一版任务只应有一个写入成功"),
    };
    let (saved, version) = store.task_versioned(&"a".into()).await.unwrap().unwrap();
    assert_eq!(saved.status, winner);
    assert_eq!(version, seq);
    assert_eq!(seq, before + 1);
    assert_eq!(store.last_seq().await.unwrap(), seq, "冲突不能留下额外事件");
}

/// #111 第 1 条：按版本条件写任务。拿旧版本写不进去，也不留下 `task.put` 事件。
async fn task_conditional_put_rejects_stale_versions(backend: Backend) {
    use ip_core::TaskStatus::*;
    let store = TestDb::on(backend).open().await;
    store.put_task(task("a", Open, 1)).await.unwrap();
    let (read, v1) = store.task_versioned(&"a".into()).await.unwrap().unwrap();
    assert_eq!(read.status, Open);
    // 两边都读到 v1：先写的一方成功，版本前进。
    let v2 = store.put_task_if(task("a", InProgress, 2), v1).await.unwrap();
    assert!(v2.is_some_and(|v| v > v1));
    let before = store.last_seq().await.unwrap();
    // 后写的一方拿着旧版本：不写，也不记事件。
    assert_eq!(store.put_task_if(task("a", Cancelled, 3), v1).await.unwrap(), None);
    assert_eq!(store.last_seq().await.unwrap(), before, "冲突时不留下没生效的事件");
    assert_eq!(store.task(&"a".into()).await.unwrap().unwrap().status, InProgress);
    // 重读到最新版本再写就行。
    let (_, latest) = store.task_versioned(&"a".into()).await.unwrap().unwrap();
    assert_eq!(Some(latest), v2);
    assert!(
        store
            .put_task_if(task("a", Cancelled, 3), latest)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(store.task(&"a".into()).await.unwrap().unwrap().status, Cancelled);
    // 不存在的任务不会被条件写建出来。
    assert_eq!(store.put_task_if(task("zz", Open, 1), latest).await.unwrap(), None);
    assert!(store.task(&"zz".into()).await.unwrap().is_none());
}

async fn approval_resolves_exactly_once(backend: Backend) {
    use ip_core::{Approval, ApprovalOption, ApprovalState, ApprovalSubject};
    let store = TestDb::on(backend).open().await;
    let card = Approval {
        id: "c1".into(),
        question: "这条消息交给谁？".into(),
        options: vec![
            ApprovalOption {
                label: "宏观".into(),
                consequence: "交给宏观研究员".into(),
            },
            ApprovalOption {
                label: "运维".into(),
                consequence: "交给运维".into(),
            },
        ],
        recommended: Some(0),
        reason: String::new(),
        subject: ApprovalSubject::Question,
        state: ApprovalState::Pending,
        created_at_ms: 1,
    };
    store.put_approval(card.clone()).await.unwrap();
    assert!(store.put_approval(card).await.is_err(), "同 id 不能建两次");
    assert_eq!(store.approvals(true, 10).await.unwrap().len(), 1);

    assert!(matches!(
        store.resolve_approval(&"c1".into(), 5, "张三").await,
        Err(StoreError::Conflict(_))
    ));
    let tasks: Vec<_> = ["张三", "李四"]
        .into_iter()
        .map(|who| {
            let store = store.clone();
            tokio::spawn(async move { store.resolve_approval(&"c1".into(), 1, who).await })
        })
        .collect();
    let mut ok = 0;
    for t in tasks {
        if t.await.unwrap().is_ok() {
            ok += 1;
        }
    }
    assert_eq!(ok, 1, "同时点两次只生效一次");
    assert!(store.approvals(true, 10).await.unwrap().is_empty());
    let all = store.approvals(false, 10).await.unwrap();
    assert!(matches!(all[0].state, ApprovalState::Resolved { choice: 1, .. }));
    assert!(matches!(
        store.resolve_approval(&"nope".into(), 0, "x").await,
        Err(StoreError::NotFound(_))
    ));
}

async fn settings_overwrite_and_survive_reopen(backend: Backend) {
    let db = TestDb::on(backend);
    {
        let store = db.open().await;
        assert_eq!(store.setting("router.spec").await.unwrap(), None);
        store
            .put_setting("router.spec", serde_json::json!({"rules": []}))
            .await
            .unwrap();
        store
            .put_setting("router.spec", serde_json::json!({"rules": [1]}))
            .await
            .unwrap();
    }
    let store = db.open().await;
    assert_eq!(
        store.setting("router.spec").await.unwrap(),
        Some(serde_json::json!({"rules": [1]}))
    );
}

async fn settings_written_together_all_or_nothing(backend: Backend) {
    use serde_json::json;
    let db = TestDb::on(backend);
    let store = db.open().await;
    let before = store.put_setting("a", json!(1)).await.unwrap();
    let last = store
        .put_settings(vec![("a".into(), json!(2)), ("b".into(), json!({"x": 1}))])
        .await
        .unwrap();
    assert_eq!(last, before + 2, "每项一条事件");
    assert_eq!(store.setting("a").await.unwrap(), Some(json!(2)));
    assert_eq!(store.setting("b").await.unwrap(), Some(json!({"x": 1})));

    // 用触发器让 `bad` 写不进去：第二项失败时，第一项也不留下。
    match backend {
        Backend::Postgres => pg(&store)
            .reader()
            .await
            .unwrap()
            .batch_execute(
                "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$;
                 CREATE TRIGGER refuse BEFORE INSERT ON settings FOR EACH ROW WHEN (NEW.key = 'bad') EXECUTE FUNCTION refuse()",
            )
            .await
            .unwrap(),
        Backend::Sqlite => rusqlite::Connection::open(db.sqlite_path())
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER refuse BEFORE INSERT ON settings WHEN NEW.key = 'bad'
                 BEGIN SELECT RAISE(ABORT, 'refused'); END",
            )
            .unwrap(),
    }
    let failed = store
        .put_settings(vec![("a".into(), json!(3)), ("bad".into(), json!(1))])
        .await;
    assert!(failed.is_err());
    assert_eq!(store.setting("a").await.unwrap(), Some(json!(2)));
    assert_eq!(store.setting("bad").await.unwrap(), None);
    // 写入任务还好好的。
    store.put_setting("a", json!(4)).await.unwrap();
}

async fn engine_sessions_upsert_without_events_and_survive_reopen(backend: Backend) {
    let db = TestDb::on(backend);
    let (agent, thread) = (ip_core::AgentId::from("ops-1"), ThreadId::from("t1"));
    {
        let store = db.open().await;
        assert_eq!(store.engine_session(&agent, &thread).await.unwrap(), None);
        let before = store.last_seq().await.unwrap();
        let mut s = crate::EngineSession {
            agent_id: agent.clone(),
            thread_id: thread.clone(),
            engine: "codex".into(),
            session_id: "sess-1".into(),
            last_message: "m1".into(),
            updated_at_ms: 1,
            used: crate::SessionUsage::default(),
        };
        store.put_engine_session(s.clone()).await.unwrap();
        s.last_message = "m2".into();
        s.updated_at_ms = 2;
        s.used = crate::SessionUsage {
            prompt_tokens: 25_006,
            cached_tokens: 12_489,
            cache_write_tokens: 12_511,
            completion_tokens: 23,
        };
        store.put_engine_session(s).await.unwrap();
        // 每轮都会更新，不写事件日志。
        assert_eq!(store.last_seq().await.unwrap(), before);
    }
    let store = db.open().await;
    let s = store.engine_session(&agent, &thread).await.unwrap().unwrap();
    assert_eq!(
        (s.session_id.as_str(), s.last_message.as_str(), s.updated_at_ms),
        ("sess-1", "m2", 2)
    );
    // 累计用量跟着会话存下来，重开还在。
    assert_eq!(
        (
            s.used.prompt_tokens,
            s.used.cached_tokens,
            s.used.cache_write_tokens,
            s.used.completion_tokens
        ),
        (25_006, 12_489, 12_511, 23)
    );
    assert_eq!(store.engine_session(&agent, &"t2".into()).await.unwrap(), None);
}

async fn team_threads_upsert_without_events_and_survive_reopen(backend: Backend) {
    let db = TestDb::on(backend);
    let (agent, thread) = (ip_core::AgentId::from("a1"), ThreadId::from("t1"));
    {
        let store = db.open().await;
        assert_eq!(store.team_thread(&agent, &thread).await.unwrap(), None);
        let before = store.last_seq().await.unwrap();
        let first = serde_json::json!({"seen": [{"id": "ctx_A", "revision": 1}], "updates": []});
        store.put_team_thread(&agent, &thread, first, 1).await.unwrap();
        let second = serde_json::json!({
            "seen": [{"id": "ctx_A", "revision": 2}],
            "updates": [{"after": "m1", "text": "团队上下文有更新\u{0}"}],
        });
        store.put_team_thread(&agent, &thread, second, 2).await.unwrap();
        // 每轮都可能更新，不写事件日志。
        assert_eq!(store.last_seq().await.unwrap(), before);
    }
    let store = db.open().await;
    let state = store.team_thread(&agent, &thread).await.unwrap().unwrap();
    assert_eq!(state["seen"][0]["revision"], 2);
    assert_eq!(state["updates"][0]["after"], "m1");
    assert_eq!(store.team_thread(&"a2".into(), &thread).await.unwrap(), None);
    assert_eq!(store.team_thread(&agent, &"t2".into()).await.unwrap(), None);
}

#[tokio::test]
async fn migrations_run_once_and_reopening_is_harmless() {
    let db = TestDb::on(Backend::Postgres);
    // 两个连接同时打开：迁移在 advisory lock 下只跑一次，谁都不报错。
    let (a, b) = tokio::join!(db.open(), db.open());
    a.append_message(text("t1", 1, "第一次")).await.unwrap();
    drop((a, b));
    let store = db.open().await;
    let client = pg(&store).reader().await.unwrap();
    let versions: i64 = client
        .query_one("SELECT COUNT(*) FROM schema_migrations", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(versions, crate::schema::MIGRATIONS.len() as i64);
    assert_eq!(store.last_seq().await.unwrap(), 1);
}

fn by_agent(thread: &str, at_ms: i64, agent: &str, body: &str) -> Message {
    let mut message = Message::text(ThreadId::from(thread), Author::Agent { agent_id: agent.into() }, body);
    message.at_ms = at_ms;
    message
}

async fn threads_remember_the_last_agent_who_replied(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    store.append_message(text("t", 1, "帮我看看 CPI")).await.unwrap();
    let last = |store: &Store| {
        let store = store.clone();
        async move { store.recent_threads(10).await.unwrap()[0].last_agent_id.clone() }
    };
    assert_eq!(last(&store).await, None, "员工还没回");
    store.append_message(by_agent("t", 2, "macro-1", "好的")).await.unwrap();
    store.append_message(text("t", 3, "再看看 PPI")).await.unwrap();
    assert_eq!(last(&store).await, Some("macro-1".into()), "人的消息不改归属");
    store
        .append_message(by_agent("t", 4, "coord-1", "我来派活"))
        .await
        .unwrap();
    assert_eq!(last(&store).await, Some("coord-1".into()));
    let between = store.threads_last_active_between(0, 10, 10).await.unwrap();
    assert_eq!(between[0].last_agent_id, Some("coord-1".into()));
}

/// 迁移 2 之前就有的对话：升级时按消息补上最后回复的员工。
#[tokio::test]
async fn migration_backfills_the_last_agent_of_old_threads() {
    let db = TestDb::on(Backend::Postgres);
    let store = db.open().await;
    store
        .append_message(by_agent("t1", 1, "macro-1", "第一版"))
        .await
        .unwrap();
    store
        .append_message(by_agent("t1", 2, "ops-1", "第二版"))
        .await
        .unwrap();
    store.append_message(text("t1", 3, "人说的")).await.unwrap();
    store.append_message(text("t2", 4, "没人回")).await.unwrap();
    // 退回迁移 1 的样子，再打开一次让迁移 2 重新跑。
    pg(&store)
        .reader()
        .await
        .unwrap()
        .batch_execute("ALTER TABLE threads DROP COLUMN last_agent_id; DELETE FROM schema_migrations WHERE version = 2")
        .await
        .unwrap();
    drop(store);
    let store = db.open().await;
    let threads = store.recent_threads(10).await.unwrap();
    let agent = |id: &str| {
        threads
            .iter()
            .find(|t| t.thread_id.as_str() == id)
            .and_then(|t| t.last_agent_id.clone())
    };
    assert_eq!(agent("t1"), Some("ops-1".into()));
    assert_eq!(agent("t2"), None);
}

async fn nul_characters_are_stored_as_replacement_characters(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    store.append_message(text("t1", 1, "工具输出\0二进制")).await.unwrap();
    let messages = store.thread_messages(&"t1".into(), None, 10).await.unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(store.search("二进制", None, 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn rejects_bad_schema_names() {
    let mut config = crate::DbConfig::new("postgres://localhost/ip");
    config.schema = "ip; DROP TABLE x".into();
    assert!(matches!(Store::connect(&config).await, Err(StoreError::Config(_))));
}

async fn channel_bindings_claim_once_and_fill_in_the_agent(backend: Backend) {
    let db = TestDb::on(backend);
    let b = crate::Binding {
        channel: "slack".into(),
        conversation: "T1/C1/1.0".into(),
        thread_id: "t1".into(),
        agent_id: None,
        requester: "U1".into(),
        created_at_ms: 1,
    };
    {
        let store = db.open().await;
        let before = store.last_seq().await.unwrap();
        assert_eq!(store.claim_binding(b.clone()).await.unwrap(), b);
        // 同一会话再来一次：返回已有的，不另开对话，不写事件。
        let other = crate::Binding {
            thread_id: "t2".into(),
            requester: "U2".into(),
            ..b.clone()
        };
        assert_eq!(store.claim_binding(other).await.unwrap(), b);
        assert_eq!(store.last_seq().await.unwrap(), before + 1);
        let events = store.events_after(before, 10).await.unwrap();
        assert_eq!(events[0].kind, "binding.put");

        let filled = store
            .set_binding_agent("slack", "T1/C1/1.0", &"macro-1".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(filled.agent_id.as_ref().map(|a| a.as_str()), Some("macro-1"));
        // 已经有员工就不再改。
        let kept = store
            .set_binding_agent("slack", "T1/C1/1.0", &"macro-2".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(kept.agent_id.as_ref().map(|a| a.as_str()), Some("macro-1"));
        assert_eq!(
            store
                .set_binding_agent("slack", "none", &"macro-2".into())
                .await
                .unwrap(),
            None
        );
    }
    let store = db.open().await;
    let by_thread = store.binding_by_thread(&"t1".into()).await.unwrap().unwrap();
    assert_eq!(
        (by_thread.conversation.as_str(), by_thread.requester.as_str()),
        ("T1/C1/1.0", "U1")
    );
    assert_eq!(by_thread.agent_id.as_ref().map(|a| a.as_str()), Some("macro-1"));
    assert_eq!(store.binding_by_thread(&"t2".into()).await.unwrap(), None);
    assert_eq!(store.binding("slack", "other").await.unwrap(), None);
}

async fn stashed_envelopes_survive_reopen_until_settled(backend: Backend) {
    use crate::{Envelope, Settle};
    let db = TestDb::on(backend);
    let store = db.open().await;
    assert!(store.stash_envelope("slack", "env-1", "{\"a\":1}").await.unwrap());
    assert!(store.stash_envelope("slack", "env-2", "{\"a\":2}").await.unwrap());
    assert!(store.stash_envelope("slack", "env-3", "{\"a\":3}").await.unwrap());
    assert!(store.stash_envelope("email", "env-1", "x").await.unwrap(), "按渠道分开");
    // 同一个 id 重推：不覆盖。
    assert!(!store.stash_envelope("slack", "env-1", "changed").await.unwrap());
    store.settle_envelope("slack", "env-2", Settle::Done).await.unwrap();
    store
        .settle_envelope("slack", "env-3", Settle::Failed("auth.test 500".into()))
        .await
        .unwrap();
    assert!(!store.inbound_seen("slack", "msg:C1:1.0").await.unwrap());
    store.remember_inbound("slack", "msg:C1:1.0").await.unwrap();
    assert!(store.inbound_seen("slack", "msg:C1:1.0").await.unwrap());
    drop(store);

    // 进程退出再打开：没处理完的还在，按收到的先后，带着失败次数。
    let store = db.open().await;
    let envelope = |id: &str, payload: &str, attempts| Envelope {
        id: id.into(),
        payload: payload.into(),
        attempts,
    };
    assert_eq!(
        store.pending_envelopes("slack", 10).await.unwrap(),
        [envelope("env-1", "{\"a\":1}", 0), envelope("env-3", "{\"a\":3}", 1)]
    );
    assert_eq!(store.pending_envelopes("slack", 1).await.unwrap().len(), 1);
    // 放弃的不再列出，过了保留期删掉。
    store
        .settle_envelope("slack", "env-3", Settle::GaveUp("还是 500".into()))
        .await
        .unwrap();
    store.settle_envelope("slack", "env-1", Settle::Done).await.unwrap();
    assert!(store.pending_envelopes("slack", 10).await.unwrap().is_empty());
    // 处理完的还认得：Slack 重推同一个信封时不再存一遍。
    assert!(!store.stash_envelope("slack", "env-1", "{\"a\":1}").await.unwrap());
    assert!(!store.stash_envelope("slack", "env-2", "{\"a\":2}").await.unwrap());
    assert!(store.pending_envelopes("slack", 10).await.unwrap().is_empty());
    // 去重记录 1 条，slack 的信封 3 个，email 的那个还没处理完，留着。
    assert_eq!(store.prune_inbound(ip_core::now_ms() + 1).await.unwrap(), 4);
    assert_eq!(store.pending_envelopes("email", 10).await.unwrap().len(), 1);
}

async fn channel_inbox_deliveries_and_cursors(backend: Backend) {
    let store = TestDb::on(backend).open().await;
    let before = store.last_seq().await.unwrap();
    assert!(store.remember_inbound("slack", "msg:C1:1.0").await.unwrap());
    assert!(!store.remember_inbound("slack", "msg:C1:1.0").await.unwrap());
    assert!(
        store.remember_inbound("email", "msg:C1:1.0").await.unwrap(),
        "按渠道分开"
    );
    assert_eq!(store.prune_inbound(ip_core::now_ms() + 1).await.unwrap(), 2);
    assert!(
        store.remember_inbound("slack", "msg:C1:1.0").await.unwrap(),
        "清理后重新算新的"
    );

    assert_eq!(store.delivery("slack", "card:a1").await.unwrap(), None);
    let d = crate::Delivery {
        channel: "slack".into(),
        item: "card:a1".into(),
        conversation: "T1/C1/1.0".into(),
        external_ref: Some("1.5".into()),
        sent: true,
        error: None,
        at_ms: 2,
    };
    store.put_delivery(d.clone()).await.unwrap();
    let report = crate::Delivery {
        item: "report:room:x.md:1234".into(),
        ..d.clone()
    };
    store.put_delivery(report.clone()).await.unwrap();
    store.prune_inbound(2).await.unwrap();
    assert_eq!(
        store.delivery("slack", &report.item).await.unwrap(),
        Some(report.clone())
    );
    store.prune_inbound(3).await.unwrap();
    assert!(store.delivery("slack", &report.item).await.unwrap().is_none());
    assert_eq!(store.delivery("slack", "card:a1").await.unwrap(), Some(d));

    assert_eq!(store.cursor("slack").await.unwrap(), None);
    store.put_cursor("slack", 41).await.unwrap();
    store.put_cursor("slack", 42).await.unwrap();
    assert_eq!(store.cursor("slack").await.unwrap(), Some(42));
    // 这些都是运行状态，不写事件日志。
    assert_eq!(store.last_seq().await.unwrap(), before);
}

async fn thread_memories_upsert_per_role_and_survive_reopen(backend: Backend) {
    use crate::{MemoryStatus, ThreadMemory};

    let db = TestDb::on(backend);
    let store = db.open().await;
    for (thread, at) in [("t-old", 100), ("t-mid", 200), ("t-new", 300)] {
        store.append_message(text(thread, at, "你好")).await.unwrap();
    }
    // 找凉下来的对话：按最后一条消息的时间取一段，新的在前。
    let ids = |rows: Vec<crate::ThreadSummary>| rows.into_iter().map(|t| t.thread_id.to_string()).collect::<Vec<_>>();
    assert_eq!(
        ids(store.threads_last_active_between(100, 200, 10).await.unwrap()),
        ["t-mid", "t-old"]
    );
    assert_eq!(
        ids(store.threads_last_active_between(0, 1000, 1).await.unwrap()),
        ["t-new"]
    );

    let before = store.last_seq().await.unwrap();
    let memory = |role: &str, thread: &str, generated_ms: i64| ThreadMemory {
        role_id: role.into(),
        thread_id: thread.into(),
        source_updated_ms: 100,
        generated_ms,
        status: MemoryStatus::Ok,
        slug: Some("收益率口径".into()),
        summary: Some("用 DGS10。".into()),
        attempts: 0,
        retry_after_ms: None,
    };
    assert_eq!(
        store.thread_memory(&"macro".into(), &"t-old".into()).await.unwrap(),
        None
    );
    store.put_thread_memory(memory("macro", "t-old", 1)).await.unwrap();
    store.put_thread_memory(memory("macro", "t-mid", 2)).await.unwrap();
    // 同一个对话，另一个岗位各存各的。
    store.put_thread_memory(memory("ops", "t-old", 3)).await.unwrap();
    let failed = ThreadMemory {
        status: MemoryStatus::Failed,
        attempts: 2,
        retry_after_ms: Some(999),
        ..memory("macro", "t-new", 4)
    };
    store.put_thread_memory(failed.clone()).await.unwrap();
    // 覆盖同一条。
    let updated = ThreadMemory {
        source_updated_ms: 150,
        summary: Some("用 DGS10，注意日期。".into()),
        ..memory("macro", "t-old", 5)
    };
    store.put_thread_memory(updated.clone()).await.unwrap();
    // 提炼结果可以重新生成，不写事件日志。
    assert_eq!(store.last_seq().await.unwrap(), before);
    drop(store);

    let store = db.open().await;
    assert_eq!(
        store.thread_memory(&"macro".into(), &"t-old".into()).await.unwrap(),
        Some(updated.clone())
    );
    assert_eq!(
        store.thread_memory(&"macro".into(), &"t-new".into()).await.unwrap(),
        Some(failed)
    );
    // 只列有摘要的，最近生成的在前；别的岗位的不混进来。
    assert_eq!(
        store.thread_memories(&"macro".into(), 10).await.unwrap(),
        vec![updated, memory("macro", "t-mid", 2)]
    );
    assert_eq!(store.thread_memories(&"ops".into(), 10).await.unwrap().len(), 1);
    assert_eq!(store.thread_memories(&"macro".into(), 1).await.unwrap().len(), 1);

    // 合并时的选择：只要还留着摘要的（失败但留着旧摘要的也算），太久没动的不选，有上限。
    let picked = |since: i64, limit: usize| {
        let store = store.clone();
        async move {
            let rows = store
                .thread_memories_for_consolidation(&"macro".into(), since, limit)
                .await
                .unwrap();
            rows.into_iter().map(|m| m.thread_id.to_string()).collect::<Vec<_>>()
        }
    };
    assert_eq!(picked(0, 10).await, ["t-old", "t-new", "t-mid"]);
    assert_eq!(picked(4, 10).await, ["t-old", "t-new"]);
    assert_eq!(picked(0, 1).await, ["t-old"]);
    store
        .put_thread_memory(ThreadMemory {
            status: MemoryStatus::Empty,
            summary: None,
            ..memory("macro", "t-mid", 9)
        })
        .await
        .unwrap();
    assert_eq!(picked(0, 10).await, ["t-old", "t-new"]);

    // 搜索：每个词都要中（标题或正文），英文不分大小写，只看本岗位有摘要的。
    let found = |terms: &[&str]| {
        let store = store.clone();
        let terms: Vec<String> = terms.iter().map(|t| (*t).to_owned()).collect();
        async move {
            let rows = store.search_thread_memories(&"macro".into(), &terms, 10).await.unwrap();
            rows.into_iter().map(|m| m.thread_id.to_string()).collect::<Vec<_>>()
        }
    };
    assert_eq!(found(&["dgs10"]).await, ["t-old"]);
    assert_eq!(found(&["口径", "日期"]).await, ["t-old"]);
    assert_eq!(found(&["口径", "没有的词"]).await, Vec::<String>::new());
    assert_eq!(found(&[]).await, Vec::<String>::new());
    assert_eq!(
        found(&["%"]).await,
        Vec::<String>::new(),
        "不是 LIKE，通配符没有特殊含义"
    );

    // 读过的记使用次数：用得多的排前面，重新提炼不清零，别的岗位和不存在的不受影响。
    let macro_role: ip_core::RoleId = "macro".into();
    assert!(
        store
            .touch_thread_memory(&macro_role, &"t-new".into(), 50)
            .await
            .unwrap()
    );
    assert!(
        store
            .touch_thread_memory(&macro_role, &"t-new".into(), 60)
            .await
            .unwrap()
    );
    assert!(
        !store
            .touch_thread_memory(&macro_role, &"nope".into(), 60)
            .await
            .unwrap()
    );
    assert_eq!(picked(0, 10).await, ["t-new", "t-old"]);
    store.put_thread_memory(memory("macro", "t-new", 7)).await.unwrap();
    assert_eq!(
        store.thread_memory_usage(&macro_role, &"t-new".into()).await.unwrap(),
        Some((2, Some(60)))
    );
    assert_eq!(
        store.thread_memory_usage(&"ops".into(), &"t-old".into()).await.unwrap(),
        Some((0, None))
    );
    // 最近用过的不算“太久没动”，哪怕生成得早。
    assert_eq!(picked(55, 10).await, ["t-new"]);
}

async fn memory_notes_are_kept_per_role_until_applied(backend: Backend) {
    let db = TestDb::on(backend);
    let store = db.open().await;
    let (macro_role, ops): (ip_core::RoleId, ip_core::RoleId) = ("macro".into(), "ops".into());
    let a = store
        .add_memory_note(&macro_role, Some(&"t1".into()), "收益率写两位小数", 100)
        .await
        .unwrap();
    let b = store
        .add_memory_note(&macro_role, None, "忘掉上周的口径", 200)
        .await
        .unwrap();
    let c = store.add_memory_note(&ops, None, "发布前先冒烟", 300).await.unwrap();
    assert!(a < b && b < c);
    assert_eq!(store.pending_memory_note_count(&macro_role).await.unwrap(), 2);

    // 用别的岗位的名义标不掉；标过的不重复标。
    store.apply_memory_notes(&ops, vec![a], 400).await.unwrap();
    store.apply_memory_notes(&macro_role, vec![a], 500).await.unwrap();
    store.apply_memory_notes(&macro_role, vec![a], 600).await.unwrap();
    drop(store);

    let store = db.open().await;
    let notes = store.memory_notes(&macro_role, 0, 10).await.unwrap();
    let seen: Vec<_> = notes.iter().map(|n| (n.id, n.text.as_str(), n.applied_ms)).collect();
    assert_eq!(seen, [(a, "收益率写两位小数", Some(500)), (b, "忘掉上周的口径", None)]);
    assert_eq!(notes[0].thread_id.as_ref().map(|t| t.as_str()), Some("t1"));
    assert_eq!(store.pending_memory_note_count(&macro_role).await.unwrap(), 1);
    // 太早的不取；条数有上限时留最近的。
    assert_eq!(store.memory_notes(&macro_role, 150, 10).await.unwrap().len(), 1);
    assert_eq!(store.memory_notes(&macro_role, 0, 1).await.unwrap()[0].id, b);
    assert_eq!(store.memory_notes(&ops, 0, 10).await.unwrap().len(), 1);

    // 人删更正：一条一条删，或整个岗位清掉；别的岗位的删不到。
    assert_eq!(store.delete_memory_notes(&ops, Some(b)).await.unwrap(), 0);
    assert_eq!(store.delete_memory_notes(&macro_role, Some(b)).await.unwrap(), 1);
    assert_eq!(store.delete_memory_notes(&macro_role, None).await.unwrap(), 1);
    assert!(store.memory_notes(&macro_role, 0, 10).await.unwrap().is_empty());
    assert_eq!(store.memory_notes(&ops, 0, 10).await.unwrap().len(), 1);
}

async fn forgotten_thread_memories_keep_their_row_but_lose_their_content(backend: Backend) {
    use crate::{MemoryStatus, ThreadMemory};

    let store = TestDb::on(backend).open().await;
    let memory = |role: &str, thread: &str| ThreadMemory {
        role_id: role.into(),
        thread_id: thread.into(),
        source_updated_ms: 100,
        generated_ms: 1,
        status: MemoryStatus::Ok,
        slug: Some("口径".into()),
        summary: Some("用 DGS10。".into()),
        attempts: 0,
        retry_after_ms: None,
    };
    for (role, thread) in [
        ("macro", "t1"),
        ("macro", "t2"),
        ("macro", "t3"),
        ("ops", "t1"),
        ("ops", "t4"),
    ] {
        store.put_thread_memory(memory(role, thread)).await.unwrap();
    }
    let (macro_role, ops): (ip_core::RoleId, ip_core::RoleId) = ("macro".into(), "ops".into());
    store.touch_thread_memory(&macro_role, &"t2".into(), 50).await.unwrap();
    let listed = |role: &ip_core::RoleId| {
        let (store, role) = (store.clone(), role.clone());
        async move {
            let rows = store.thread_memories_with_usage(&role, 10).await.unwrap();
            rows.into_iter()
                .map(|(m, used, at)| (m.thread_id.to_string(), used, at))
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(listed(&macro_role).await.len(), 3);
    assert!(listed(&macro_role).await.contains(&("t2".into(), 1, Some(50))));

    // 抹一条：行还在，记成没什么可记的，提炼时的对话时间不变（没有新消息就不会再提炼）。
    assert_eq!(
        store
            .forget_thread_memories(Some(&macro_role), Some(&"t2".into()))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        store
            .forget_thread_memories(Some(&macro_role), Some(&"t2".into()))
            .await
            .unwrap(),
        0
    );
    let row = store.thread_memory(&macro_role, &"t2".into()).await.unwrap().unwrap();
    assert_eq!(
        (row.status, row.summary, row.source_updated_ms),
        (MemoryStatus::Empty, None, 100)
    );
    // 抹一个对话在各岗位下的全部；抹一个岗位的全部；什么都不指定时不动。
    assert_eq!(store.forget_thread_memories(None, Some(&"t1".into())).await.unwrap(), 2);
    assert_eq!(store.forget_thread_memories(None, None).await.unwrap(), 0);
    assert_eq!(listed(&ops).await.len(), 1);
    assert_eq!(store.forget_thread_memories(Some(&macro_role), None).await.unwrap(), 1);
    assert!(listed(&macro_role).await.is_empty());
    assert_eq!(listed(&ops).await.len(), 1);
}

fn turn(agent: &str, role: &str, thread: &str, started: i64, finished: i64, steps: u32, ok: bool) -> TurnRecord {
    TurnRecord {
        agent_id: agent.into(),
        role_id: role.into(),
        thread_id: thread.into(),
        started_ms: started,
        finished_ms: finished,
        steps,
        ok,
        cost_usd: 0.01 * f64::from(steps),
        error: (!ok).then(|| format!("模型报错{}", "很长".repeat(400))),
    }
}

async fn turns_record_and_summarize(backend: Backend) {
    use ip_core::{Approval, ApprovalOption, ApprovalState, ApprovalSubject, TaskStatus::*};
    let store = TestDb::on(backend).open().await;
    let before = store.last_seq().await.unwrap();
    store
        .record_turn(turn("r1", "macro", "t1", 100, 200, 3, true))
        .await
        .unwrap();
    store
        .record_turn(turn("r1", "macro", "t1", 300, 450, 4, false))
        .await
        .unwrap();
    store
        .record_turn(turn("r2", "macro", "t2", 120, 180, 2, true))
        .await
        .unwrap();
    store
        .record_turn(turn("o1", "ops", "t3", 500, 900, 9, true))
        .await
        .unwrap();
    assert_eq!(store.last_seq().await.unwrap(), before, "轮次不进事件日志");

    let totals = store.turn_totals(&["t1".into(), "t9".into()]).await.unwrap();
    assert_eq!(totals.len(), 1, "没有记录的对话不在结果里");
    assert_eq!(
        totals[&ThreadId::from("t1")],
        TurnTotals {
            turns: 2,
            steps: 7,
            active_ms: 250,
            last_finished_ms: 450
        }
    );
    assert!(store.turn_totals(&[]).await.unwrap().is_empty());

    let in_threads = store.turns_in_threads(&["t1".into()]).await.unwrap();
    assert_eq!(in_threads.iter().map(|t| t.started_ms).collect::<Vec<_>>(), [100, 300]);
    let failed = &in_threads[1];
    assert!(!failed.ok);
    assert_eq!(
        failed.error.as_ref().unwrap().chars().count(),
        TURN_ERROR_CHARS,
        "失败原因截短"
    );

    let ok_only = store.recent_turns(&"macro".into(), true, 10).await.unwrap();
    assert_eq!(ok_only.iter().map(|t| t.finished_ms).collect::<Vec<_>>(), [200, 180]);
    let all = store.recent_turns(&"macro".into(), false, 1).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].finished_ms, 450);

    let last = store
        .last_turns(&["r1".into(), "o1".into(), "nobody".into()])
        .await
        .unwrap();
    let mut last: Vec<_> = last.iter().map(|t| (t.agent_id.to_string(), t.finished_ms)).collect();
    last.sort();
    assert_eq!(last, [("o1".to_string(), 900), ("r1".to_string(), 450)]);

    let cost = store.turn_cost_since(210).await.unwrap();
    assert!(
        (cost[&RoleId::from("macro")] - 0.04).abs() < 1e-9,
        "只算 210 之后结束的"
    );
    assert!((cost[&RoleId::from("ops")] - 0.09).abs() < 1e-9);

    // 做完的任务按岗位找。
    let mut done = task("d1", Done, 50);
    done.role = Some("macro".into());
    store.put_task(done).await.unwrap();
    let mut old = task("d0", Done, 5);
    old.role = Some("macro".into());
    store.put_task(old).await.unwrap();
    let mut open = task("d2", InProgress, 60);
    open.role = Some("macro".into());
    store.put_task(open).await.unwrap();
    let found = store.done_tasks(&"macro".into(), 10, 10).await.unwrap();
    assert_eq!(found.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["d1"]);
    assert!(store.done_tasks(&"ops".into(), 0, 10).await.unwrap().is_empty());

    // 员工提问卡片按对话找，别的卡片不算。
    let card = |id: &str, subject: ApprovalSubject, at: i64| Approval {
        id: id.into(),
        question: "要哪个口径？".into(),
        options: vec![ApprovalOption {
            label: "同比".into(),
            consequence: "按同比算".into(),
        }],
        recommended: None,
        reason: String::new(),
        subject,
        state: ApprovalState::Pending,
        created_at_ms: at,
    };
    let asked = |thread: &str| ApprovalSubject::AgentQuestion {
        agent_id: "r1".into(),
        thread_id: thread.into(),
    };
    store.put_approval(card("q2", asked("t1"), 320)).await.unwrap();
    store.put_approval(card("q1", asked("t1"), 150)).await.unwrap();
    store.put_approval(card("q3", asked("t2"), 160)).await.unwrap();
    store
        .put_approval(card("q4", ApprovalSubject::Question, 170))
        .await
        .unwrap();
    let times = store.question_times(&["t1".into(), "t3".into()]).await.unwrap();
    assert_eq!(times, [(ThreadId::from("t1"), 150), (ThreadId::from("t1"), 320)]);
}

async fn plans_upsert_keep_first_and_count_revisions(backend: Backend) {
    use ip_core::{PlanStep, PlanStepStatus::*};
    let store = TestDb::on(backend).open().await;
    let step = |s: &str, status, needs_human| PlanStep {
        step: s.into(),
        status,
        needs_human,
    };
    let first = store
        .put_plan(
            "t1".into(),
            "a1".into(),
            vec![
                step("取数", InProgress, false),
                step("选口径", Pending, true),
                step("写报告", Pending, false),
            ],
            None,
            100,
        )
        .await
        .unwrap();
    assert_eq!(
        (first.revisions, first.first_total, first.created_ms, first.updated_ms),
        (1, 3, 100, 100)
    );
    let before = store.last_seq().await.unwrap();
    let second = store
        .put_plan(
            "t1".into(),
            "a1".into(),
            vec![step("取数", Completed, false), step("写报告", InProgress, false)],
            Some("口径人已经定了，去掉那一步".into()),
            250,
        )
        .await
        .unwrap();
    assert_eq!(
        (
            second.revisions,
            second.first_total,
            second.created_ms,
            second.updated_ms
        ),
        (2, 3, 100, 250)
    );
    assert_eq!(store.last_seq().await.unwrap(), before, "计划不进事件日志");
    assert_eq!(first.done_ms, None, "还没做完过一步");
    assert_eq!(second.done_ms, Some(250), "做完一步的时刻");
    // 改了说法、做完的步数没变：做完的时刻不动。
    let third = store
        .put_plan(
            "t1".into(),
            "a1".into(),
            vec![step("取数", Completed, false), step("写报告和图", InProgress, false)],
            None,
            300,
        )
        .await
        .unwrap();
    assert_eq!((third.updated_ms, third.done_ms), (300, Some(250)));
    let fourth = store
        .put_plan(
            "t1".into(),
            "a1".into(),
            vec![step("取数", Completed, false), step("写报告和图", Completed, false)],
            None,
            420,
        )
        .await
        .unwrap();
    assert_eq!(fourth.done_ms, Some(420));
    let got = store.plans_for_threads(&["t1".into(), "t2".into()]).await.unwrap();
    assert_eq!(got.len(), 1);
    let p = &got[&ThreadId::from("t1")];
    assert_eq!(p.steps.len(), 2);
    assert_eq!(p.steps[1].status, Completed);
    assert_eq!(p.done_ms, Some(420));
    assert!(store.plans_for_threads(&[]).await.unwrap().is_empty());
}

async fn attachments_keep_their_bytes_and_messages_keep_only_the_reference(backend: Backend) {
    use ip_core::{Attachment, Author, Message};
    let store = TestDb::on(backend).open().await;
    let png = Attachment {
        id: "att-1".into(),
        name: "图.png".into(),
        mime: "image/png".into(),
        bytes: 4,
    };
    store
        .put_attachment(
            png.clone(),
            "abcd".into(),
            vec![0x89, b'P', b'N', b'G'],
            "张三的电脑",
            100,
        )
        .await
        .unwrap();
    assert_eq!(store.attachment(&"att-1".into()).await.unwrap(), Some(png.clone()));
    assert_eq!(store.attachment(&"nope".into()).await.unwrap(), None);
    let data = store.attachment_data(&["att-1".into(), "nope".into()]).await.unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[&"att-1".into()], (png.clone(), vec![0x89, b'P', b'N', b'G']));
    // 同一个 id 不能再存一次。
    assert!(
        store
            .put_attachment(png.clone(), "abcd".into(), vec![1], "x", 101)
            .await
            .is_err()
    );

    // 消息里只有引用；读回来一样，旧消息（没有 attachments）照旧能读。
    let m = Message::with_attachments("t1".into(), Author::human("张三"), "看图", vec![png]);
    store.append_message(m.clone()).await.unwrap();
    let back = store.thread_messages(&"t1".into(), None, 10).await.unwrap();
    assert_eq!(back, vec![m]);
    let json = serde_json::to_value(&back[0].body).unwrap();
    assert_eq!(json["attachments"][0]["id"], "att-1");
    let plain = serde_json::to_value(ip_core::Body::text("你好")).unwrap();
    assert!(plain.get("attachments").is_none(), "没有附件时不写这一项：{plain}");
}

async fn documents_keep_the_text_they_were_turned_into(backend: Backend) {
    use ip_core::{Attachment, MIME_DOCX, MIME_PDF};
    let store = TestDb::on(backend).open().await;
    let doc = |id: &str, mime: &str| Attachment {
        id: id.into(),
        name: format!("{id}.bin"),
        mime: mime.into(),
        bytes: 3,
    };
    store
        .put_attachment_with_text(
            doc("pdf", MIME_PDF),
            "h".into(),
            vec![1, 2, 3],
            Some("第一页\0内容".into()),
            "张三",
            1,
        )
        .await
        .unwrap();
    store
        .put_attachment_with_text(doc("scan", MIME_PDF), "h".into(), vec![1, 2, 3], None, "张三", 1)
        .await
        .unwrap();
    store
        .put_attachment(doc("docx", MIME_DOCX), "h".into(), vec![1, 2, 3], "张三", 1)
        .await
        .unwrap();
    let texts = store
        .attachment_texts(&["pdf".into(), "scan".into(), "docx".into(), "nope".into()])
        .await
        .unwrap();
    assert_eq!(texts.len(), 1, "没转出字的、没转过的、找不到的都不在里面：{texts:?}");
    assert_eq!(
        texts[&"pdf".into()],
        "第一页\u{FFFD}内容",
        "NUL 换掉，PostgreSQL 的文本里不能有它"
    );
    assert!(store.attachment_texts(&[]).await.unwrap().is_empty());
    // 内容照旧是原文件。
    assert_eq!(
        store.attachment_data(&["pdf".into()]).await.unwrap()[&"pdf".into()].1,
        vec![1, 2, 3]
    );
}

/// 删除附件（D-61）：只留说明，内容和转出来的文字清空；读不到内容、不能再发，删过的再删不改删除人。
async fn deleted_attachments_keep_only_their_description(backend: Backend) {
    use ip_core::{Attachment, MIME_PDF};
    let store = TestDb::on(backend).open().await;
    let pdf = Attachment {
        id: "pdf".into(),
        name: "季报.pdf".into(),
        mime: MIME_PDF.into(),
        bytes: 3,
    };
    store
        .put_attachment_with_text(pdf.clone(), "h".into(), vec![1, 2, 3], Some("一季度".into()), "张三", 1)
        .await
        .unwrap();
    store
        .put_attachment(
            Attachment {
                id: "keep".into(),
                ..pdf.clone()
            },
            "h".into(),
            vec![4],
            "张三",
            1,
        )
        .await
        .unwrap();
    assert_eq!(
        store.delete_attachment(&"pdf".into(), "管理员甲", 5).await.unwrap(),
        Some(pdf.clone())
    );
    assert_eq!(
        store.delete_attachment(&"nope".into(), "管理员甲", 5).await.unwrap(),
        None
    );
    // 内容、文字、说明都取不到了；没删的照旧。
    let data = store.attachment_data(&["pdf".into(), "keep".into()]).await.unwrap();
    assert_eq!(data.keys().map(|k| k.as_str()).collect::<Vec<_>>(), ["keep"]);
    assert!(store.attachment_texts(&["pdf".into()]).await.unwrap().is_empty());
    assert!(store.attachment(&"pdf".into()).await.unwrap().is_none());
    assert!(store.attachment(&"keep".into()).await.unwrap().is_some());
    let deleted = store
        .deleted_attachments(&["pdf".into(), "keep".into(), "nope".into()])
        .await
        .unwrap();
    assert_eq!(deleted.into_iter().map(|k| k.to_string()).collect::<Vec<_>>(), ["pdf"]);
    // 再删一次：照样回说明，删除时刻和删除人不变。
    assert_eq!(
        store.delete_attachment(&"pdf".into(), "管理员乙", 9).await.unwrap(),
        Some(pdf)
    );
    let sql = "SELECT deleted_ms, deleted_by, length(data) FROM attachments WHERE id = 'pdf'";
    let row: (Option<i64>, Option<String>, i32) = match &store.inner.reads {
        Reads::Postgres(reader) => {
            let row = reader.query_one(sql, &[]).await.unwrap();
            (row.get(0), row.get(1), row.get(2))
        }
        Reads::Sqlite(reader) => reader
            .read(move |c| Ok(c.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?))
            .await
            .unwrap(),
    };
    assert_eq!(
        row,
        (Some(5), Some("管理员甲".into()), 0),
        "删除时刻和人不变，内容清空了"
    );
}
