//! SQLite 的写线程。一次取出所有已排队的写请求，放进同一个事务；每个请求有自己的保存点，
//! 一个请求失败（比如 id 重复）只回滚它自己。
//!
//! 事务用 `BEGIN IMMEDIATE` 开：开头就拿到写锁，另一个进程同时在写同一个库时排队，
//! 所以事件的 seq 按提交顺序递增，按 seq 读事件日志的不会漏掉晚提交、seq 却更小的事件。

use ip_core::{AgentId, Approval, ApprovalId, ApprovalState, Author, Message, PlanStep, Task, ThreadId};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Params, Row, ffi, params};
use tokio::sync::{mpsc, oneshot};

use super::reader::{BINDING_SQL, attachment_row, binding_row, plan_row};
use crate::writer::{Finish, Handle, MAX_BATCH, Op, clean_text, finish, preview, to_jsonb};
use crate::{
    Binding, Delivery, EngineSession, Guard, PlanRecord, Result, Seq, Settle, StoreError, TURN_ERROR_CHARS,
    ThreadMemory, TurnRecord, segment,
};

/// 启动写线程。所有 `Handle` 都被丢弃后线程写完排着的请求、关掉连接，最后放开 `guard`。
pub(super) fn spawn(conn: Connection, guard: Option<Guard>) -> Result<Handle> {
    let (handle, receiver) = Handle::channel();
    std::thread::Builder::new()
        .name("ip-store-writer".into())
        .spawn(move || {
            run(conn, receiver);
            drop(guard);
        })
        .map_err(|e| StoreError::Config(format!("起不了写线程：{e}")))?;
    Ok(handle)
}

fn run(conn: Connection, mut receiver: mpsc::UnboundedReceiver<Op>) {
    while let Some(first) = receiver.blocking_recv() {
        let mut ops = vec![first];
        while ops.len() < MAX_BATCH {
            match receiver.try_recv() {
                Ok(op) => ops.push(op),
                Err(_) => break,
            }
        }
        run_batch(&conn, ops);
    }
}

/// 在一个事务里执行一批请求，提交后把结果交给各自的调用方。
pub(super) fn run_batch(conn: &Connection, ops: Vec<Op>) {
    Batch::begin(conn, ops.len()).run(ops);
}

/// 一个事务和它的结果。结果等提交以后才交给调用方。
struct Batch<'a> {
    conn: &'a Connection,
    finishes: Vec<Finish>,
    /// 整个事务已经废了的原因（开不了事务、磁盘满等）；之后的请求不再执行，全部按这个原因报错。
    broken: Option<String>,
}

impl<'a> Batch<'a> {
    fn begin(conn: &'a Connection, len: usize) -> Self {
        Self {
            conn,
            finishes: Vec::with_capacity(len),
            broken: exec(conn, "BEGIN IMMEDIATE").err().map(|e| e.to_string()),
        }
    }

    fn run(mut self, ops: Vec<Op>) {
        for op in ops {
            apply(&mut self, op);
        }
        let error = self
            .broken
            .take()
            .or_else(|| exec(self.conn, "COMMIT").err().map(|e| e.to_string()));
        // 提交失败时事务可能还开着，不回滚的话下一批连事务都开不了。
        if !self.conn.is_autocommit()
            && let Err(error) = self.conn.execute_batch("ROLLBACK")
        {
            tracing::error!(%error, "数据库事务回滚失败");
        }
        if let Some(error) = &error {
            tracing::error!(%error, "数据库事务提交失败，本批写入全部回滚");
        }
        for finish in self.finishes {
            finish(error.as_deref());
        }
    }

    /// 在保存点里执行一个请求：失败只回滚它自己。
    fn step<T: Send + 'static>(
        &mut self,
        reply: oneshot::Sender<Result<T>>,
        work: impl FnOnce(&Connection) -> Result<T>,
    ) {
        let result = match &self.broken {
            Some(reason) => Err(StoreError::Batch(reason.clone())),
            None => self.savepoint(work),
        };
        self.finishes.push(finish(reply, result));
    }

    fn savepoint<T>(&mut self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let result = exec(self.conn, "SAVEPOINT op")
            .map_err(StoreError::from)
            .and_then(|()| work(self.conn));
        let closed = match &result {
            Ok(_) => exec(self.conn, "RELEASE op"),
            Err(_) => exec(self.conn, "ROLLBACK TO op").and_then(|()| exec(self.conn, "RELEASE op")),
        };
        // 磁盘满、读写出错这类错误，SQLite 会自己回滚整个事务，保存点跟着没了：这一批前面做的也都没了。
        if let Err(error) = closed {
            self.broken = Some(match &result {
                Err(cause) => cause.to_string(),
                Ok(_) => error.to_string(),
            });
        }
        result
    }
}

fn exec(conn: &Connection, sql: &str) -> rusqlite::Result<()> {
    conn.prepare_cached(sql)?.execute([]).map(|_| ())
}

fn execute(conn: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<usize> {
    conn.prepare_cached(sql)?.execute(params)
}

fn query_opt<T>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
    map: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Option<T>> {
    conn.prepare_cached(sql)?.query_row(params, map).optional()
}

fn is_unique_violation(error: &rusqlite::Error) -> bool {
    matches!(error, rusqlite::Error::SqliteFailure(e, _)
        if e.code == ErrorCode::ConstraintViolation
            && matches!(e.extended_code, ffi::SQLITE_CONSTRAINT_UNIQUE | ffi::SQLITE_CONSTRAINT_PRIMARYKEY))
}

fn apply(batch: &mut Batch<'_>, op: Op) {
    match op {
        Op::AppendMessage { message, reply } => batch.step(reply, |c| append_message(c, &message)),
        Op::PutTask { task, reply } => batch.step(reply, |c| put_task(c, &task)),
        Op::PutTaskIf { task, expected, reply } => batch.step(reply, |c| put_task_if(c, &task, expected)),
        Op::PutApproval { approval, reply } => batch.step(reply, |c| put_approval(c, &approval)),
        Op::PutSettings { values, reply } => batch.step(reply, |c| {
            let mut last = 0;
            for (key, value) in &values {
                last = put_setting(c, key, value)?;
            }
            Ok(last)
        }),
        Op::ResolveApproval { id, choice, by, reply } => {
            batch.step(reply, |c| resolve_approval(c, &id, choice, &by));
        }
        Op::PutEngineSession { session, reply } => batch.step(reply, |c| put_engine_session(c, &session)),
        Op::PutTeamThread {
            agent,
            thread,
            state,
            at_ms,
            reply,
        } => batch.step(reply, |c| {
            execute(
                c,
                "INSERT INTO team_context_threads (agent_id, thread_id, state, updated_at_ms) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (agent_id, thread_id) DO UPDATE SET
                     state = excluded.state, updated_at_ms = excluded.updated_at_ms",
                params![
                    clean_text(agent.as_str()),
                    clean_text(thread.as_str()),
                    to_jsonb(&state)?,
                    at_ms
                ],
            )?;
            Ok(())
        }),
        Op::RecordTurn { turn, reply } => batch.step(reply, |c| record_turn(c, &turn)),
        Op::PutAttachment {
            attachment,
            sha256,
            data,
            text,
            uploaded_by,
            at_ms,
            reply,
        } => batch.step(reply, |c| {
            // 事件里只记说明，不记内容：一个附件最大好几 MiB。
            let payload = to_jsonb(&serde_json::json!({ "attachment": &attachment, "sha256": &sha256 }))?;
            event(c, "attachment.put", &payload)?;
            execute(
                c,
                "INSERT INTO attachments (id, name, mime, bytes, sha256, data, created_ms, uploaded_by, text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    clean_text(attachment.id.as_str()),
                    clean_text(&attachment.name),
                    clean_text(&attachment.mime),
                    i64::try_from(attachment.bytes).unwrap_or(i64::MAX),
                    sha256,
                    data,
                    at_ms,
                    clean_text(&uploaded_by),
                    text.as_deref().map(clean_text),
                ],
            )?;
            Ok(())
        }),
        Op::DeleteAttachment { id, by, at_ms, reply } => batch.step(reply, |c| {
            // 删过的再删不改删除时刻和删除人；没有这个附件时什么都不记。
            let deleted = query_opt(
                c,
                "UPDATE attachments SET data = X'', text = NULL,
                     deleted_ms = COALESCE(deleted_ms, ?2), deleted_by = COALESCE(deleted_by, ?3)
                 WHERE id = ?1
                 RETURNING id, name, mime, bytes",
                params![clean_text(id.as_str()), at_ms, clean_text(&by)],
                attachment_row,
            )?;
            if deleted.is_some() {
                let payload = to_jsonb(&serde_json::json!({ "id": id.as_str(), "by": &by }))?;
                event(c, "attachment.delete", &payload)?;
            }
            Ok(deleted)
        }),
        Op::PutPlan {
            thread,
            agent,
            steps,
            explanation,
            at_ms,
            reply,
        } => batch.step(reply, |c| {
            put_plan(c, &thread, &agent, &steps, explanation.as_deref(), at_ms)
        }),
        Op::PutThreadMemory { memory, reply } => batch.step(reply, |c| put_thread_memory(c, &memory)),
        Op::AddMemoryNote {
            role,
            thread,
            text,
            at_ms,
            reply,
        } => batch.step(reply, |c| {
            execute(
                c,
                "INSERT INTO memory_notes (role_id, created_ms, thread_id, text) VALUES (?1, ?2, ?3, ?4)",
                params![
                    role.as_str(),
                    at_ms,
                    thread.as_ref().map(ThreadId::as_str),
                    clean_text(&text)
                ],
            )?;
            Ok(c.last_insert_rowid())
        }),
        Op::ApplyMemoryNotes {
            role,
            ids,
            at_ms,
            reply,
        } => batch.step(reply, |c| {
            execute(
                c,
                "UPDATE memory_notes SET applied_ms = ?3
                 WHERE role_id = ?1 AND id IN (SELECT value FROM json_each(?2)) AND applied_ms IS NULL",
                params![role.as_str(), serde_json::to_string(&ids)?, at_ms],
            )?;
            Ok(())
        }),
        Op::ForgetThreadMemories { role, thread, reply } => batch.step(reply, |c| {
            if role.is_none() && thread.is_none() {
                return Ok(0);
            }
            Ok(execute(
                c,
                "UPDATE memory_thread_summaries
                 SET status = 'empty', summary = NULL, slug = NULL, attempts = 0, retry_after_ms = NULL
                 WHERE (?1 IS NULL OR role_id = ?1) AND (?2 IS NULL OR thread_id = ?2) AND summary IS NOT NULL",
                params![
                    role.as_ref().map(ip_core::RoleId::as_str),
                    thread.as_ref().map(ThreadId::as_str)
                ],
            )?)
        }),
        Op::DeleteMemoryNotes { role, id, reply } => batch.step(reply, |c| {
            Ok(execute(
                c,
                "DELETE FROM memory_notes WHERE role_id = ?1 AND (?2 IS NULL OR id = ?2)",
                params![role.as_str(), id],
            )?)
        }),
        Op::RevokeThreadMemoryNotes { thread, at_ms, reply } => batch.step(reply, |c| {
            let deleted = execute(
                c,
                "DELETE FROM memory_notes WHERE thread_id = ?1 AND applied_ms IS NULL",
                params![thread.as_str()],
            )?;
            let revoked = execute(
                c,
                "UPDATE memory_notes SET revoked_ms = ?2
                 WHERE thread_id = ?1 AND applied_ms IS NOT NULL AND revoked_ms IS NULL",
                params![thread.as_str(), at_ms],
            )?;
            Ok(deleted + revoked)
        }),
        Op::TouchThreadMemory {
            role,
            thread,
            at_ms,
            reply,
        } => batch.step(reply, |c| {
            let changed = execute(
                c,
                "UPDATE memory_thread_summaries SET usage_count = usage_count + 1, last_usage_ms = ?3
                 WHERE role_id = ?1 AND thread_id = ?2",
                params![role.as_str(), thread.as_str(), at_ms],
            )?;
            Ok(changed > 0)
        }),
        Op::ClaimBinding { binding, reply } => batch.step(reply, |c| claim_binding(c, &binding)),
        Op::SetBindingAgent {
            channel,
            conversation,
            agent,
            reply,
        } => batch.step(reply, |c| set_binding_agent(c, &channel, &conversation, &agent)),
        Op::RememberInbound { channel, key, reply } => batch.step(reply, |c| {
            let inserted = execute(
                c,
                "INSERT INTO channel_inbox (channel, dedupe_key, at_ms) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
                params![clean_text(&channel), clean_text(&key), ip_core::now_ms()],
            )?;
            Ok(inserted == 1)
        }),
        Op::PruneInbound { before_ms, reply } => batch.step(reply, |c| {
            let inbox = execute(c, "DELETE FROM channel_inbox WHERE at_ms < ?1", [before_ms])?;
            let dropped = execute(
                c,
                "DELETE FROM channel_envelopes WHERE state != 'pending' AND received_ms < ?1",
                [before_ms],
            )?;
            // 只有报告按七天去重；卡片引用和原有消息记录沿用原来的保留规则。
            // 用 GLOB 不用 LIKE：SQLite 的 LIKE 不分大小写。
            let reports = execute(
                c,
                "DELETE FROM channel_deliveries WHERE item GLOB 'report:*' AND at_ms < ?1",
                [before_ms],
            )?;
            Ok(inbox + dropped + reports)
        }),
        Op::StashEnvelope {
            channel,
            id,
            payload,
            reply,
        } => batch.step(reply, |c| {
            let inserted = execute(
                c,
                "INSERT INTO channel_envelopes (channel, id, payload, received_ms) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT DO NOTHING",
                params![
                    clean_text(&channel),
                    clean_text(&id),
                    clean_text(&payload),
                    ip_core::now_ms()
                ],
            )?;
            Ok(inserted == 1)
        }),
        Op::SettleEnvelope {
            channel,
            id,
            settle,
            reply,
        } => batch.step(reply, |c| settle_envelope(c, &channel, &id, &settle)),
        Op::PutDelivery { delivery, reply } => batch.step(reply, |c| put_delivery(c, &delivery)),
        Op::PutCursor { channel, seq, reply } => batch.step(reply, |c| {
            execute(
                c,
                "INSERT INTO channel_cursors (channel, seq) VALUES (?1, ?2)
                 ON CONFLICT (channel) DO UPDATE SET seq = excluded.seq",
                params![channel, seq],
            )?;
            Ok(())
        }),
    }
}

fn event(c: &Connection, kind: &str, payload: &str) -> Result<Seq> {
    execute(
        c,
        "INSERT INTO events (at_ms, kind, payload) VALUES (?1, ?2, ?3)",
        params![ip_core::now_ms(), kind, payload],
    )?;
    Ok(c.last_insert_rowid())
}

fn append_message(c: &Connection, message: &Message) -> Result<Seq> {
    let json = to_jsonb(message)?;
    let seq = event(c, "message.appended", &json)?;
    let text = message.searchable_text().map(clean_text);
    let inserted = execute(
        c,
        "INSERT INTO messages (id, thread_id, at_ms, text, json, seq) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            clean_text(message.id.as_str()),
            clean_text(message.thread_id.as_str()),
            message.at_ms,
            text,
            json,
            seq
        ],
    );
    match inserted {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(StoreError::DuplicateMessage(message.id.clone())),
        Err(error) => return Err(error.into()),
    }
    let pos = c.last_insert_rowid();
    if let Some(body) = text.as_deref().and_then(segment::fts_text) {
        execute(
            c,
            "INSERT INTO messages_fts (rowid, body) VALUES (?1, ?2)",
            params![pos, body],
        )?;
    }
    // 员工的消息记下是谁，人和系统的消息不动它：对话列表按它把对话归到员工名下。
    let agent = match &message.author {
        Author::Agent { agent_id } => Some(clean_text(agent_id.as_str())),
        _ => None,
    };
    execute(
        c,
        "INSERT INTO threads (id, last_at_ms, message_count, preview, last_agent_id) VALUES (?1, ?2, 1, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET
             last_at_ms = MAX(threads.last_at_ms, excluded.last_at_ms),
             message_count = threads.message_count + 1,
             preview = COALESCE(excluded.preview, threads.preview),
             last_agent_id = COALESCE(excluded.last_agent_id, threads.last_agent_id)",
        params![
            clean_text(message.thread_id.as_str()),
            message.at_ms,
            text.as_deref().map(preview),
            agent
        ],
    )?;
    Ok(seq)
}

fn put_task(c: &Connection, task: &Task) -> Result<Seq> {
    let json = to_jsonb(task)?;
    let seq = event(c, "task.put", &json)?;
    let status = serde_json::to_value(task.status)?;
    execute(
        c,
        "INSERT INTO tasks (id, status, updated_at_ms, json, seq) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (id) DO UPDATE SET status = excluded.status, updated_at_ms = excluded.updated_at_ms,
             json = excluded.json, seq = excluded.seq",
        params![
            clean_text(task.id.as_str()),
            status.as_str().unwrap_or("open"),
            task.updated_at_ms,
            json,
            seq
        ],
    )?;
    Ok(seq)
}

/// 条件更新（#111 第 1 条）：任务现在的版本还是调用方读到的 `expected` 才写，返回新版本；
/// 已经被别人改过（或任务不在了）就什么都不写、不记事件，返回 `None`，由调用方重读再改。
fn put_task_if(c: &Connection, task: &Task, expected: Seq) -> Result<Option<Seq>> {
    let current: Option<Seq> = query_opt(
        c,
        "SELECT seq FROM tasks WHERE id = ?1",
        [clean_text(task.id.as_str())],
        |row| row.get(0),
    )?;
    if current != Some(expected) {
        return Ok(None);
    }
    put_task(c, task).map(Some)
}

fn put_setting(c: &Connection, key: &str, value: &serde_json::Value) -> Result<Seq> {
    let json = to_jsonb(value)?;
    let payload = to_jsonb(&serde_json::json!({ "key": key, "value": value }))?;
    let seq = event(c, "setting.put", &payload)?;
    execute(
        c,
        "INSERT INTO settings (key, json, seq) VALUES (?1, ?2, ?3)
         ON CONFLICT (key) DO UPDATE SET json = excluded.json, seq = excluded.seq",
        params![clean_text(key), json, seq],
    )?;
    Ok(seq)
}

fn put_approval(c: &Connection, approval: &Approval) -> Result<Seq> {
    let json = to_jsonb(approval)?;
    let seq = event(c, "approval.created", &json)?;
    let inserted = execute(
        c,
        "INSERT INTO approvals (id, pending, created_at_ms, json, seq) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            clean_text(approval.id.as_str()),
            approval.is_pending(),
            approval.created_at_ms,
            json,
            seq
        ],
    );
    match inserted {
        Ok(_) => Ok(seq),
        Err(error) if is_unique_violation(&error) => Err(StoreError::Conflict(format!("审批 {} 已存在", approval.id))),
        Err(error) => Err(error.into()),
    }
}

/// 检查和改状态在同一个写事务里，同一张卡片被两个人同时点也只会生效一次。
fn resolve_approval(c: &Connection, id: &ApprovalId, choice: u32, by: &str) -> Result<Approval> {
    let json: Option<String> = query_opt(c, "SELECT json FROM approvals WHERE id = ?1", [id.as_str()], |row| {
        row.get(0)
    })?;
    let Some(json) = json else {
        return Err(StoreError::NotFound(format!("审批 {id}")));
    };
    let mut approval: Approval = serde_json::from_str(&json)?;
    if let ApprovalState::Resolved { choice, by, .. } = &approval.state {
        return Err(StoreError::Conflict(format!(
            "这张卡片已由 {by} 选了第 {} 项",
            choice + 1
        )));
    }
    if choice as usize >= approval.options.len() {
        return Err(StoreError::Conflict(format!("没有第 {} 个选项", choice + 1)));
    }
    approval.state = ApprovalState::Resolved {
        choice,
        by: by.to_string(),
        at_ms: ip_core::now_ms(),
    };
    let json = to_jsonb(&approval)?;
    let seq = event(c, "approval.resolved", &json)?;
    execute(
        c,
        "UPDATE approvals SET pending = FALSE, json = ?2, seq = ?3 WHERE id = ?1",
        params![id.as_str(), json, seq],
    )?;
    Ok(approval)
}

/// 引擎会话是运行状态，不写事件：每轮都会更新，写进事件日志只会让日志膨胀。
fn put_engine_session(c: &Connection, s: &EngineSession) -> Result<()> {
    execute(
        c,
        "INSERT INTO engine_sessions
             (agent_id, thread_id, engine, session_id, last_message, updated_at_ms, used_prompt_tokens,
              used_cached_tokens, used_cache_write_tokens, used_completion_tokens)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT (agent_id, thread_id) DO UPDATE SET
             engine = excluded.engine, session_id = excluded.session_id,
             last_message = excluded.last_message, updated_at_ms = excluded.updated_at_ms,
             used_prompt_tokens = excluded.used_prompt_tokens,
             used_cached_tokens = excluded.used_cached_tokens,
             used_cache_write_tokens = excluded.used_cache_write_tokens,
             used_completion_tokens = excluded.used_completion_tokens",
        params![
            clean_text(s.agent_id.as_str()),
            clean_text(s.thread_id.as_str()),
            clean_text(&s.engine),
            clean_text(&s.session_id),
            clean_text(s.last_message.as_str()),
            s.updated_at_ms,
            s.used.prompt_tokens,
            s.used.cached_tokens,
            s.used.cache_write_tokens,
            s.used.completion_tokens,
        ],
    )?;
    Ok(())
}

fn record_turn(c: &Connection, t: &TurnRecord) -> Result<()> {
    let error = t
        .error
        .as_deref()
        .map(|e| clean_text(e).chars().take(TURN_ERROR_CHARS).collect::<String>());
    execute(
        c,
        "INSERT INTO turns (agent_id, role_id, thread_id, started_ms, finished_ms, steps, ok, cost_usd, error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            clean_text(t.agent_id.as_str()),
            clean_text(t.role_id.as_str()),
            clean_text(t.thread_id.as_str()),
            t.started_ms,
            t.finished_ms,
            t.steps,
            t.ok,
            if t.cost_usd.is_finite() { t.cost_usd } else { 0.0 },
            error,
        ],
    )?;
    Ok(())
}

fn put_plan(
    c: &Connection,
    thread: &ThreadId,
    agent: &AgentId,
    steps: &[PlanStep],
    explanation: Option<&str>,
    at_ms: i64,
) -> Result<PlanRecord> {
    let json = serde_json::to_string(steps)?;
    let total = i64::try_from(steps.len()).unwrap_or(i64::MAX);
    let done = steps
        .iter()
        .filter(|s| s.status == ip_core::PlanStepStatus::Completed)
        .count();
    let done = i64::try_from(done).unwrap_or(i64::MAX);
    // 做完的步数变了才更新 done_ms；改计划但做完的步数没变时留着原来的。
    let mut statement = c.prepare_cached(
        "INSERT INTO plans (thread_id, agent_id, steps, explanation, created_ms, updated_ms, revisions, first_total,
                            done_steps, done_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, 1, ?6, ?7, CASE WHEN ?7 > 0 THEN ?5 END)
         ON CONFLICT (thread_id) DO UPDATE SET
             agent_id = excluded.agent_id, steps = excluded.steps, explanation = excluded.explanation,
             updated_ms = excluded.updated_ms, revisions = plans.revisions + 1,
             done_steps = excluded.done_steps,
             done_ms = CASE
                 WHEN excluded.done_steps = 0 THEN NULL
                 WHEN excluded.done_steps <> plans.done_steps THEN excluded.updated_ms
                 ELSE COALESCE(plans.done_ms, plans.updated_ms)
             END
         RETURNING thread_id, agent_id, steps, explanation, created_ms, updated_ms, revisions, first_total, done_ms",
    )?;
    statement.query_row(
        params![
            clean_text(thread.as_str()),
            clean_text(agent.as_str()),
            clean_text(&json),
            explanation.map(clean_text),
            at_ms,
            total,
            done
        ],
        |row| Ok(plan_row(row)),
    )?
}

/// 覆盖提炼结果，但保留使用计数：它记的是这条记忆被用过多少，重新提炼不该清零。
fn put_thread_memory(c: &Connection, m: &ThreadMemory) -> Result<()> {
    execute(
        c,
        "INSERT INTO memory_thread_summaries
             (role_id, thread_id, source_updated_ms, generated_ms, status, slug, summary, attempts, retry_after_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (role_id, thread_id) DO UPDATE SET
             source_updated_ms = excluded.source_updated_ms, generated_ms = excluded.generated_ms,
             status = excluded.status, slug = excluded.slug, summary = excluded.summary,
             attempts = excluded.attempts, retry_after_ms = excluded.retry_after_ms",
        params![
            clean_text(m.role_id.as_str()),
            clean_text(m.thread_id.as_str()),
            m.source_updated_ms,
            m.generated_ms,
            m.status.as_str(),
            m.slug.as_deref().map(clean_text),
            m.summary.as_deref().map(clean_text),
            m.attempts,
            m.retry_after_ms,
        ],
    )?;
    Ok(())
}

/// 外部会话还没有绑定时写入新绑定（事件 `binding.put`）；已经有了就原样返回已有的，不写事件。
/// 同一个会话几乎同时来两条消息时，只有第一条开启对话。
fn claim_binding(c: &Connection, b: &Binding) -> Result<Binding> {
    if let Some(existing) = find_binding(c, &b.channel, &b.conversation)? {
        return Ok(existing);
    }
    write_binding(c, b)?;
    Ok(b.clone())
}

/// 绑定里还没记员工时补上（D-05）；已经有员工或没有这个绑定时不改，返回现在的绑定。
fn set_binding_agent(c: &Connection, channel: &str, conversation: &str, agent: &AgentId) -> Result<Option<Binding>> {
    let Some(mut b) = find_binding(c, channel, conversation)? else {
        return Ok(None);
    };
    if b.agent_id.is_none() {
        b.agent_id = Some(agent.clone());
        write_binding(c, &b)?;
    }
    Ok(Some(b))
}

fn find_binding(c: &Connection, channel: &str, conversation: &str) -> Result<Option<Binding>> {
    Ok(query_opt(
        c,
        BINDING_SQL,
        params![clean_text(channel), clean_text(conversation)],
        binding_row,
    )?)
}

fn write_binding(c: &Connection, b: &Binding) -> Result<()> {
    let seq = event(c, "binding.put", &to_jsonb(b)?)?;
    execute(
        c,
        "INSERT INTO channel_bindings (channel, conversation, thread_id, agent_id, requester, created_at_ms, seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (channel, conversation) DO UPDATE SET agent_id = excluded.agent_id, seq = excluded.seq",
        params![
            clean_text(&b.channel),
            clean_text(&b.conversation),
            clean_text(b.thread_id.as_str()),
            b.agent_id.as_ref().map(|a| clean_text(a.as_str())),
            clean_text(&b.requester),
            b.created_at_ms,
            seq,
        ],
    )?;
    Ok(())
}

fn settle_envelope(c: &Connection, channel: &str, id: &str, settle: &Settle) -> Result<()> {
    match settle {
        // 处理完的留到保留期满再删：Slack 重推同一个信封时还认得出来。
        Settle::Done => execute(
            c,
            "UPDATE channel_envelopes SET state = 'done', payload = '', error = NULL WHERE channel = ?1 AND id = ?2",
            params![channel, id],
        )?,
        Settle::Failed(error) => execute(
            c,
            "UPDATE channel_envelopes SET attempts = attempts + 1, error = ?3 WHERE channel = ?1 AND id = ?2",
            params![channel, id, clean_text(error)],
        )?,
        Settle::GaveUp(error) => execute(
            c,
            "UPDATE channel_envelopes SET attempts = attempts + 1, error = ?3, state = 'dropped'
             WHERE channel = ?1 AND id = ?2",
            params![channel, id, clean_text(error)],
        )?,
    };
    Ok(())
}

fn put_delivery(c: &Connection, d: &Delivery) -> Result<()> {
    execute(
        c,
        "INSERT INTO channel_deliveries (channel, item, conversation, external_ref, state, error, at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (channel, item) DO UPDATE SET conversation = excluded.conversation,
             external_ref = excluded.external_ref, state = excluded.state, error = excluded.error,
             at_ms = excluded.at_ms",
        params![
            clean_text(&d.channel),
            clean_text(&d.item),
            clean_text(&d.conversation),
            d.external_ref.as_deref().map(clean_text),
            if d.sent { "sent" } else { "failed" },
            d.error.as_deref().map(clean_text),
            d.at_ms,
        ],
    )?;
    Ok(())
}
