//! PostgreSQL 后端的读取。写入见 `writer.rs`，建表见 `schema.rs`。

use std::collections::{HashMap, HashSet};

use deadpool_postgres::Pool;
use ip_core::{
    AgentId, Approval, ApprovalId, Attachment, AttachmentId, Message, MessageId, RoleId, Task, TaskId, ThreadId,
};
use tokio_postgres::Row;
use tokio_postgres::types::ToSql;

use crate::{
    Binding, Delivery, EngineSession, Envelope, MemoryNote, MemoryStatus, PlanRecord, RANK_WINDOW, Result,
    SEARCH_RECENT_ROWS, SearchHit, Seq, SessionUsage, StoreError, StoredEvent, ThreadFilter, ThreadKind, ThreadMemory,
    ThreadSummary, TurnRecord, TurnTotals, limit_param, match_query, to_u32,
};

/// 按执行对话找任务。表达式和迁移 0006 的索引 `tasks_by_thread` 一字不差，改一处要改另一处。
pub(crate) const TASK_BY_THREAD_SQL: &str = "SELECT json::text FROM tasks WHERE json->>'thread_id' = $1 LIMIT 1";
/// 按派活对话列任务，走迁移 0006 的 `tasks_by_origin_thread`（连 `id` 的顺序也在索引里）。
pub(crate) const TASKS_FROM_THREAD_SQL: &str =
    "SELECT json::text FROM tasks WHERE json->>'origin_thread_id' = $1 ORDER BY id";

/// 连接池里的连接，预编译语句按连接缓存。
pub(crate) struct Reader {
    pool: Pool,
}

impl Reader {
    pub(crate) fn new(pool: Pool) -> Self {
        Self { pool }
    }

    pub async fn task_versioned(&self, id: &TaskId) -> Result<Option<(Task, Seq)>> {
        match self
            .query_opt("SELECT json::text, seq FROM tasks WHERE id = $1", &[&id.as_str()])
            .await?
        {
            Some(row) => Ok(Some((serde_json::from_str(row.get::<_, &str>(0))?, row.get(1)))),
            None => Ok(None),
        }
    }

    pub async fn task(&self, id: &TaskId) -> Result<Option<Task>> {
        self.json_opt("SELECT json::text FROM tasks WHERE id = $1", &[&id.as_str()])
            .await
    }

    pub async fn task_by_thread(&self, thread: &ThreadId) -> Result<Option<Task>> {
        self.json_opt(TASK_BY_THREAD_SQL, &[&thread.as_str()]).await
    }

    pub async fn tasks_from_thread(&self, origin: &ThreadId) -> Result<Vec<Task>> {
        self.json_rows(TASKS_FROM_THREAD_SQL, &[&origin.as_str()]).await
    }

    pub async fn tasks(&self, open_only: bool, limit: usize) -> Result<Vec<Task>> {
        let sql = if open_only {
            "SELECT json::text FROM tasks WHERE status NOT IN ('done', 'cancelled') ORDER BY updated_at_ms DESC LIMIT $1"
        } else {
            "SELECT json::text FROM tasks ORDER BY updated_at_ms DESC LIMIT $1"
        };
        self.json_rows(sql, &[&limit_param(limit)]).await
    }

    pub async fn setting(&self, key: &str) -> Result<Option<serde_json::Value>> {
        self.json_opt("SELECT json::text FROM settings WHERE key = $1", &[&key])
            .await
    }

    pub async fn approvals(&self, pending_only: bool, limit: usize) -> Result<Vec<Approval>> {
        let sql = if pending_only {
            "SELECT json::text FROM approvals WHERE pending ORDER BY created_at_ms DESC LIMIT $1"
        } else {
            "SELECT json::text FROM approvals ORDER BY created_at_ms DESC LIMIT $1"
        };
        self.json_rows(sql, &[&limit_param(limit)]).await
    }

    pub async fn search(&self, query: &str, thread: Option<&ThreadId>, limit: usize) -> Result<Vec<SearchHit>> {
        let Some(matcher) = match_query(query) else {
            return Ok(Vec::new());
        };
        let limit = limit_param(limit);
        if let Some(thread) = thread {
            let rows = self
                .query(&search_sql(""), &[&matcher, &thread.as_str(), &limit, &i64::MAX])
                .await?;
            return Ok(rows.iter().map(search_hit).collect());
        }
        let none: Option<&str> = None;
        let last: i64 = self
            .query_one("SELECT COALESCE(MAX(pos), 0)::bigint FROM messages", &[])
            .await?
            .get(0);
        let mut rows_back = SEARCH_RECENT_ROWS;
        loop {
            if rows_back >= last {
                let rows = self
                    .query(&search_sql(""), &[&matcher, &none, &limit, &RANK_WINDOW])
                    .await?;
                return Ok(rows.iter().map(search_hit).collect());
            }
            let rows = self
                .query(
                    &search_sql("AND pos > $5"),
                    &[&matcher, &none, &limit, &RANK_WINDOW, &(last - rows_back)],
                )
                .await?;
            if rows.first().is_some_and(|row| row.get::<_, i64>(4) >= RANK_WINDOW) {
                return Ok(rows.iter().map(search_hit).collect());
            }
            rows_back = rows_back.saturating_mul(4);
        }
    }

    pub async fn thread_messages(
        &self,
        thread: &ThreadId,
        before_ms: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let mut messages: Vec<Message> = self
            .json_rows(
                "SELECT json::text FROM messages WHERE thread_id = $1 AND at_ms < $2 \
                 ORDER BY at_ms DESC, pos DESC LIMIT $3",
                &[&thread.as_str(), &before_ms.unwrap_or(i64::MAX), &limit_param(limit)],
            )
            .await?;
        messages.reverse();
        Ok(messages)
    }

    pub async fn binding(&self, channel: &str, conversation: &str) -> Result<Option<Binding>> {
        let row = self.query_opt(BINDING_SQL, &[&channel, &conversation]).await?;
        Ok(row.map(|row| binding_from(channel, conversation, &row)))
    }

    pub async fn binding_by_thread(&self, thread: &ThreadId) -> Result<Option<Binding>> {
        let row = self
            .query_opt(
                "SELECT channel, conversation FROM channel_bindings WHERE thread_id = $1",
                &[&thread.as_str()],
            )
            .await?;
        match row {
            Some(row) => self.binding(row.get(0), row.get(1)).await,
            None => Ok(None),
        }
    }

    pub async fn inbound_seen(&self, channel: &str, key: &str) -> Result<bool> {
        Ok(self
            .query_opt(
                "SELECT 1 FROM channel_inbox WHERE channel = $1 AND dedupe_key = $2",
                &[&channel, &key],
            )
            .await?
            .is_some())
    }

    pub async fn pending_envelopes(&self, channel: &str, limit: usize) -> Result<Vec<Envelope>> {
        let rows = self
            .query(
                "SELECT id, payload, attempts FROM channel_envelopes
                 WHERE channel = $1 AND state = 'pending' ORDER BY pos LIMIT $2",
                &[&channel, &limit_param(limit)],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|row| Envelope {
                id: row.get(0),
                payload: row.get(1),
                attempts: to_u32(row.get(2)),
            })
            .collect())
    }

    pub async fn delivery(&self, channel: &str, item: &str) -> Result<Option<Delivery>> {
        let row = self
            .query_opt(
                "SELECT conversation, external_ref, state, error, at_ms FROM channel_deliveries
                 WHERE channel = $1 AND item = $2",
                &[&channel, &item],
            )
            .await?;
        Ok(row.map(|row| Delivery {
            channel: channel.to_string(),
            item: item.to_string(),
            conversation: row.get(0),
            external_ref: row.get(1),
            sent: row.get::<_, &str>(2) == "sent",
            error: row.get(3),
            at_ms: row.get(4),
        }))
    }

    pub async fn cursor(&self, channel: &str) -> Result<Option<Seq>> {
        Ok(self
            .query_opt("SELECT seq FROM channel_cursors WHERE channel = $1", &[&channel])
            .await?
            .map(|row| row.get(0)))
    }

    pub async fn events_after(&self, after: Seq, limit: usize) -> Result<Vec<StoredEvent>> {
        let rows = self
            .query(
                "SELECT seq, kind, payload::text FROM events WHERE seq > $1 ORDER BY seq LIMIT $2",
                &[&after, &limit_param(limit)],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|row| StoredEvent {
                seq: row.get(0),
                kind: row.get(1),
                payload: row.get(2),
            })
            .collect())
    }

    pub async fn approval(&self, id: &ApprovalId) -> Result<Option<Approval>> {
        self.json_opt("SELECT json::text FROM approvals WHERE id = $1", &[&id.as_str()])
            .await
    }

    pub async fn attachment_texts(&self, ids: &[AttachmentId]) -> Result<HashMap<AttachmentId, String>> {
        if ids.is_empty() {
            return Ok(Default::default());
        }
        let ids: Vec<&str> = ids.iter().map(AttachmentId::as_str).collect();
        let rows = self
            .query(
                "SELECT id, text FROM attachments WHERE id = ANY($1) AND text IS NOT NULL",
                &[&ids],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|r| (AttachmentId::from(r.get::<_, String>(0)), r.get::<_, String>(1)))
            .collect())
    }

    pub async fn deleted_attachments(&self, ids: &[AttachmentId]) -> Result<HashSet<AttachmentId>> {
        if ids.is_empty() {
            return Ok(Default::default());
        }
        let ids: Vec<&str> = ids.iter().map(AttachmentId::as_str).collect();
        let rows = self
            .query(
                "SELECT id FROM attachments WHERE id = ANY($1) AND deleted_ms IS NOT NULL",
                &[&ids],
            )
            .await?;
        Ok(rows.iter().map(|r| AttachmentId::from(r.get::<_, String>(0))).collect())
    }

    pub async fn attachment(&self, id: &AttachmentId) -> Result<Option<Attachment>> {
        let row = self
            .query_opt(
                "SELECT id, name, mime, bytes FROM attachments WHERE id = $1 AND deleted_ms IS NULL",
                &[&id.as_str()],
            )
            .await?;
        Ok(row.map(|r| attachment_row(&r)))
    }

    pub async fn attachment_data(&self, ids: &[AttachmentId]) -> Result<HashMap<AttachmentId, (Attachment, Vec<u8>)>> {
        if ids.is_empty() {
            return Ok(Default::default());
        }
        let ids: Vec<&str> = ids.iter().map(AttachmentId::as_str).collect();
        let rows = self
            .query(
                "SELECT id, name, mime, bytes, data FROM attachments WHERE id = ANY($1) AND deleted_ms IS NULL",
                &[&ids],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|r| {
                let a = attachment_row(r);
                (a.id.clone(), (a, r.get::<_, Vec<u8>>(4)))
            })
            .collect())
    }

    pub async fn plans_for_threads(&self, threads: &[ThreadId]) -> Result<HashMap<ThreadId, PlanRecord>> {
        if threads.is_empty() {
            return Ok(Default::default());
        }
        let ids: Vec<&str> = threads.iter().map(ThreadId::as_str).collect();
        let rows = self
            .query(
                &format!("SELECT {PLAN_COLUMNS} FROM plans WHERE thread_id = ANY($1)"),
                &[&ids],
            )
            .await?;
        rows.iter()
            .map(|row| plan_row(row).map(|p| (p.thread_id.clone(), p)))
            .collect()
    }

    pub async fn turn_totals(&self, threads: &[ThreadId]) -> Result<HashMap<ThreadId, TurnTotals>> {
        if threads.is_empty() {
            return Ok(Default::default());
        }
        let ids: Vec<&str> = threads.iter().map(ThreadId::as_str).collect();
        let rows = self
            .query(
                "SELECT thread_id, COUNT(*), COALESCE(SUM(steps), 0)::bigint,
                        COALESCE(SUM(finished_ms - started_ms), 0)::bigint, MAX(finished_ms)
                 FROM turns WHERE thread_id = ANY($1) GROUP BY thread_id",
                &[&ids],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|row| {
                let totals = TurnTotals {
                    turns: to_u32(row.get(1)),
                    steps: to_u32(row.get(2)),
                    active_ms: row.get::<_, i64>(3).max(0),
                    last_finished_ms: row.get(4),
                };
                (ThreadId::from(row.get::<_, String>(0)), totals)
            })
            .collect())
    }

    pub async fn turns_in_threads(&self, threads: &[ThreadId]) -> Result<Vec<TurnRecord>> {
        if threads.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<&str> = threads.iter().map(ThreadId::as_str).collect();
        let rows = self
            .query(
                &format!(
                    "SELECT {TURN_COLUMNS} FROM turns WHERE thread_id = ANY($1) ORDER BY thread_id, started_ms, id"
                ),
                &[&ids],
            )
            .await?;
        Ok(rows.iter().map(turn_row).collect())
    }

    pub async fn recent_turns(&self, role: &RoleId, ok_only: bool, limit: usize) -> Result<Vec<TurnRecord>> {
        let rows = self
            .query(
                &format!(
                    "SELECT {TURN_COLUMNS} FROM turns WHERE role_id = $1 AND (ok OR NOT $2)
                     ORDER BY finished_ms DESC, id DESC LIMIT $3"
                ),
                &[&role.as_str(), &ok_only, &limit_param(limit)],
            )
            .await?;
        Ok(rows.iter().map(turn_row).collect())
    }

    pub async fn last_turns(&self, agents: &[AgentId]) -> Result<Vec<TurnRecord>> {
        if agents.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<&str> = agents.iter().map(AgentId::as_str).collect();
        let rows = self
            .query(
                &format!(
                    "SELECT t.* FROM unnest($1::text[]) AS a(id),
                     LATERAL (SELECT {TURN_COLUMNS} FROM turns WHERE agent_id = a.id
                              ORDER BY finished_ms DESC, id DESC LIMIT 1) AS t"
                ),
                &[&ids],
            )
            .await?;
        Ok(rows.iter().map(turn_row).collect())
    }

    pub async fn turn_cost_since(&self, since_ms: i64) -> Result<HashMap<RoleId, f64>> {
        let rows = self
            .query(
                "SELECT role_id, SUM(cost_usd) FROM turns WHERE finished_ms >= $1 GROUP BY role_id",
                &[&since_ms],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|row| (RoleId::from(row.get::<_, String>(0)), row.get::<_, f64>(1)))
            .collect())
    }

    pub async fn done_tasks(&self, role: &RoleId, since_ms: i64, limit: usize) -> Result<Vec<Task>> {
        self.json_rows(
            "SELECT json::text FROM tasks WHERE status = 'done' AND updated_at_ms >= $2 AND json->>'role' = $1
             ORDER BY updated_at_ms DESC LIMIT $3",
            &[&role.as_str(), &since_ms, &limit_param(limit)],
        )
        .await
    }

    pub async fn question_times(&self, threads: &[ThreadId]) -> Result<Vec<(ThreadId, i64)>> {
        if threads.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<&str> = threads.iter().map(ThreadId::as_str).collect();
        let rows = self
            .query(
                "SELECT json->'subject'->>'thread_id', created_at_ms FROM approvals
                 WHERE json->'subject'->>'thread_id' = ANY($1) AND json->'subject'->>'kind' = 'agent_question'
                 ORDER BY 1, 2",
                &[&ids],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|row| (ThreadId::from(row.get::<_, String>(0)), row.get::<_, i64>(1)))
            .collect())
    }

    pub async fn team_thread(&self, agent: &AgentId, thread: &ThreadId) -> Result<Option<serde_json::Value>> {
        self.json_opt(
            "SELECT state::text FROM team_context_threads WHERE agent_id = $1 AND thread_id = $2",
            &[&agent.as_str(), &thread.as_str()],
        )
        .await
    }

    pub async fn engine_session(&self, agent: &AgentId, thread: &ThreadId) -> Result<Option<EngineSession>> {
        let row = self
            .query_opt(
                "SELECT engine, session_id, last_message, updated_at_ms, used_prompt_tokens,
                        used_cached_tokens, used_cache_write_tokens, used_completion_tokens
                 FROM engine_sessions WHERE agent_id = $1 AND thread_id = $2",
                &[&agent.as_str(), &thread.as_str()],
            )
            .await?;
        Ok(row.map(|row| EngineSession {
            agent_id: agent.clone(),
            thread_id: thread.clone(),
            engine: row.get(0),
            session_id: row.get(1),
            last_message: MessageId::from(row.get::<_, String>(2)),
            updated_at_ms: row.get(3),
            used: SessionUsage {
                prompt_tokens: to_u32(row.get(4)),
                cached_tokens: to_u32(row.get(5)),
                cache_write_tokens: to_u32(row.get(6)),
                completion_tokens: to_u32(row.get(7)),
            },
        }))
    }

    pub async fn thread_memories_with_usage(
        &self,
        role: &RoleId,
        limit: usize,
    ) -> Result<Vec<(ThreadMemory, u32, Option<i64>)>> {
        let rows = self
            .query(
                "SELECT role_id, thread_id, source_updated_ms, generated_ms, status, slug, summary, \
                 attempts, retry_after_ms, usage_count, last_usage_ms FROM memory_thread_summaries \
                 WHERE role_id = $1 AND summary IS NOT NULL AND status != 'empty' \
                 ORDER BY generated_ms DESC, thread_id LIMIT $2",
                &[&role.as_str(), &limit_param(limit)],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|row| (thread_memory_row(row), to_u32(row.get(9)), row.get(10)))
            .collect())
    }

    pub async fn memory_notes(&self, role: &RoleId, since_ms: i64, limit: usize) -> Result<Vec<MemoryNote>> {
        let rows = self
            .query(
                "SELECT id, role_id, created_ms, thread_id, text, applied_ms FROM memory_notes \
                 WHERE role_id = $1 AND created_ms >= $2 AND revoked_ms IS NULL \
                 ORDER BY created_ms DESC, id DESC LIMIT $3",
                &[&role.as_str(), &since_ms, &limit_param(limit)],
            )
            .await?;
        let mut notes: Vec<MemoryNote> = rows
            .iter()
            .map(|row| MemoryNote {
                id: row.get(0),
                role_id: RoleId::from(row.get::<_, String>(1)),
                created_ms: row.get(2),
                thread_id: row.get::<_, Option<String>>(3).map(ThreadId::from),
                text: row.get(4),
                applied_ms: row.get(5),
            })
            .collect();
        notes.reverse();
        Ok(notes)
    }

    pub async fn revoked_memory_notes(&self, role: &RoleId) -> Result<Vec<(i64, String)>> {
        let rows = self
            .query(
                "SELECT id, text FROM memory_notes WHERE role_id = $1 AND revoked_ms IS NOT NULL \
                 ORDER BY created_ms, id",
                &[&role.as_str()],
            )
            .await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    pub async fn pending_memory_note_count(&self, role: &RoleId) -> Result<usize> {
        let row = self
            .query_one(
                "SELECT COUNT(*) FROM memory_notes WHERE role_id = $1 AND applied_ms IS NULL",
                &[&role.as_str()],
            )
            .await?;
        Ok(usize::try_from(row.get::<_, i64>(0)).unwrap_or(0))
    }

    pub async fn thread_memory_usage(&self, role: &RoleId, thread: &ThreadId) -> Result<Option<(u32, Option<i64>)>> {
        Ok(self
            .query_opt(
                "SELECT usage_count, last_usage_ms FROM memory_thread_summaries WHERE role_id = $1 AND thread_id = $2",
                &[&role.as_str(), &thread.as_str()],
            )
            .await?
            .map(|row| (to_u32(row.get(0)), row.get(1))))
    }

    pub async fn thread_memory(&self, role: &RoleId, thread: &ThreadId) -> Result<Option<ThreadMemory>> {
        Ok(self
            .query_opt(
                &format!("{THREAD_MEMORY_COLUMNS} WHERE role_id = $1 AND thread_id = $2"),
                &[&role.as_str(), &thread.as_str()],
            )
            .await?
            .map(|row| thread_memory_row(&row)))
    }

    pub async fn thread_memories(&self, role: &RoleId, limit: usize) -> Result<Vec<ThreadMemory>> {
        let rows = self
            .query(
                &format!(
                    "{THREAD_MEMORY_COLUMNS} WHERE role_id = $1 AND status = 'ok' \
                     ORDER BY generated_ms DESC, thread_id LIMIT $2"
                ),
                &[&role.as_str(), &limit_param(limit)],
            )
            .await?;
        Ok(rows.iter().map(thread_memory_row).collect())
    }

    pub async fn search_thread_memories(
        &self,
        role: &RoleId,
        terms: &[String],
        limit: usize,
    ) -> Result<Vec<ThreadMemory>> {
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        // 只折叠 ASCII 字母，和以前 SQLite 的 lower() 一样：词在 Rust 里转小写，库里用 C 排序规则的
        // lower()（只改 ASCII，也比按语言规则转换快得多），再用 strpos 找子串。
        let terms: Vec<String> = terms.iter().map(|t| t.to_ascii_lowercase()).collect();
        let mut sql = format!("{THREAD_MEMORY_COLUMNS} WHERE role_id = $1 AND status = 'ok'");
        for i in 0..terms.len() {
            let n = i + 3;
            sql.push_str(&format!(
                " AND (strpos(lower(summary COLLATE \"C\"), ${n}) > 0 \
                   OR strpos(lower(COALESCE(slug, '') COLLATE \"C\"), ${n}) > 0)"
            ));
        }
        sql.push_str(" ORDER BY generated_ms DESC, thread_id LIMIT $2");
        let role = role.as_str();
        let limit = limit_param(limit);
        let mut params: Vec<&(dyn ToSql + Sync)> = vec![&role, &limit];
        params.extend(terms.iter().map(|t| t as &(dyn ToSql + Sync)));
        let rows = self.query(&sql, &params).await?;
        Ok(rows.iter().map(thread_memory_row).collect())
    }

    pub async fn thread_memories_for_consolidation(
        &self,
        role: &RoleId,
        active_since_ms: i64,
        limit: usize,
    ) -> Result<Vec<ThreadMemory>> {
        let rows = self
            .query(
                &format!(
                    "{THREAD_MEMORY_COLUMNS} WHERE role_id = $1 AND summary IS NOT NULL AND status != 'empty' \
                     AND COALESCE(last_usage_ms, generated_ms) >= $2 \
                     ORDER BY usage_count DESC, COALESCE(last_usage_ms, generated_ms) DESC, thread_id LIMIT $3"
                ),
                &[&role.as_str(), &active_since_ms, &limit_param(limit)],
            )
            .await?;
        Ok(rows.iter().map(thread_memory_row).collect())
    }

    pub async fn threads_last_active_between(
        &self,
        from_ms: i64,
        until_ms: i64,
        limit: usize,
    ) -> Result<Vec<ThreadSummary>> {
        let rows = self
            .query(
                "SELECT id, last_at_ms, message_count, preview, last_agent_id FROM threads \
                 WHERE last_at_ms BETWEEN $1 AND $2 ORDER BY last_at_ms DESC LIMIT $3",
                &[&from_ms, &until_ms, &limit_param(limit)],
            )
            .await?;
        Ok(rows.iter().map(thread_summary_row).collect())
    }

    pub async fn threads_where(&self, limit: usize, filter: &ThreadFilter) -> Result<Vec<ThreadSummary>> {
        let agent = filter.agent.as_ref().map(AgentId::as_str);
        let exclude: Vec<&str> = filter.exclude_agents.iter().map(AgentId::as_str).collect();
        let rows = self
            .query(
                "SELECT id, last_at_ms, message_count, preview, last_agent_id,                  EXISTS (SELECT 1 FROM tasks t WHERE t.json->>'thread_id' = threads.id)                  FROM threads                  WHERE ($2::text IS NULL OR last_agent_id = $2)                  AND (last_agent_id IS NULL OR NOT (last_agent_id = ANY($3)))                  ORDER BY last_at_ms DESC LIMIT $1",
                &[&limit_param(limit), &agent, &exclude],
            )
            .await?;
        Ok(rows
            .iter()
            .map(|row| {
                let mut t = thread_summary_row(row);
                if row.get::<_, bool>(5) {
                    t.kind = ThreadKind::Task;
                }
                t
            })
            .collect())
    }

    pub async fn last_seq(&self) -> Result<Seq> {
        Ok(self
            .query_one("SELECT COALESCE(MAX(seq), 0)::bigint FROM events", &[])
            .await?
            .get(0))
    }

    pub async fn analyze(&self) -> Result<()> {
        let client = self.reader().await?;
        client.batch_execute("ANALYZE").await?;
        Ok(())
    }

    pub async fn size_bytes(&self) -> Result<i64> {
        Ok(self
            .query_one(
                "SELECT COALESCE(SUM(pg_total_relation_size(c.oid)), 0)::bigint FROM pg_class c \
                 JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = current_schema() AND c.relkind = 'r'",
                &[],
            )
            .await?
            .get(0))
    }

    pub(crate) async fn reader(&self) -> Result<deadpool_postgres::Object> {
        self.pool.get().await.map_err(|e| StoreError::Pool(e.to_string()))
    }

    async fn query(&self, sql: &str, params: &[&(dyn ToSql + Sync)]) -> Result<Vec<Row>> {
        let client = self.reader().await?;
        let statement = client.prepare_cached(sql).await?;
        Ok(client.query(&statement, params).await?)
    }

    async fn query_opt(&self, sql: &str, params: &[&(dyn ToSql + Sync)]) -> Result<Option<Row>> {
        let client = self.reader().await?;
        let statement = client.prepare_cached(sql).await?;
        Ok(client.query_opt(&statement, params).await?)
    }

    pub(crate) async fn query_one(&self, sql: &str, params: &[&(dyn ToSql + Sync)]) -> Result<Row> {
        let client = self.reader().await?;
        let statement = client.prepare_cached(sql).await?;
        Ok(client.query_one(&statement, params).await?)
    }

    /// 只返回一列 `json::text` 的查询，反序列化成 `T`。
    async fn json_rows<T: serde::de::DeserializeOwned>(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Vec<T>> {
        self.query(sql, params)
            .await?
            .iter()
            .map(|row| Ok(serde_json::from_str(row.get::<_, &str>(0))?))
            .collect()
    }

    async fn json_opt<T: serde::de::DeserializeOwned>(
        &self,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<Option<T>> {
        match self.query_opt(sql, params).await? {
            Some(row) => Ok(Some(serde_json::from_str(row.get::<_, &str>(0))?)),
            None => Ok(None),
        }
    }
}

pub(crate) const PLAN_COLUMNS: &str =
    "thread_id, agent_id, steps::text, explanation, created_ms, updated_ms, revisions, first_total, done_ms";

pub(crate) fn attachment_row(row: &Row) -> Attachment {
    Attachment {
        id: AttachmentId::from(row.get::<_, String>(0)),
        name: row.get(1),
        mime: row.get(2),
        bytes: u64::try_from(row.get::<_, i64>(3)).unwrap_or(0),
    }
}

pub(crate) fn plan_row(row: &Row) -> Result<PlanRecord> {
    Ok(PlanRecord {
        thread_id: ThreadId::from(row.get::<_, String>(0)),
        agent_id: AgentId::from(row.get::<_, String>(1)),
        steps: serde_json::from_str(row.get::<_, &str>(2))?,
        explanation: row.get(3),
        created_ms: row.get(4),
        updated_ms: row.get(5),
        revisions: to_u32(row.get(6)),
        first_total: to_u32(row.get(7)),
        done_ms: row.get(8),
    })
}

const TURN_COLUMNS: &str = "agent_id, role_id, thread_id, started_ms, finished_ms, steps, ok, cost_usd, error";

fn turn_row(row: &Row) -> TurnRecord {
    TurnRecord {
        agent_id: AgentId::from(row.get::<_, String>(0)),
        role_id: RoleId::from(row.get::<_, String>(1)),
        thread_id: ThreadId::from(row.get::<_, String>(2)),
        started_ms: row.get(3),
        finished_ms: row.get(4),
        steps: to_u32(row.get(5)),
        ok: row.get(6),
        cost_usd: row.get(7),
        error: row.get(8),
    }
}

pub(crate) const BINDING_SQL: &str = "SELECT thread_id, agent_id, requester, created_at_ms FROM channel_bindings
     WHERE channel = $1 AND conversation = $2";

pub(crate) fn binding_from(channel: &str, conversation: &str, row: &Row) -> Binding {
    Binding {
        channel: channel.to_string(),
        conversation: conversation.to_string(),
        thread_id: ThreadId::from(row.get::<_, String>(0)),
        agent_id: row.get::<_, Option<String>>(1).map(AgentId::from),
        requester: row.get(2),
        created_at_ms: row.get(3),
    }
}

/// 搜索语句：`$1` 查询、`$2` 对话（可空）、`$3` 返回几条、`$4` 排序窗口；`extra` 是额外条件。
/// 第 5 列是窗口里一共有几条命中。
fn search_sql(extra: &str) -> String {
    format!(
        "WITH f AS ( \
             SELECT pos, id, thread_id, at_ms, text, search FROM messages \
             WHERE search @@ $1::text::tsquery AND ($2::text IS NULL OR thread_id = $2) {extra} \
             ORDER BY pos DESC LIMIT $4 \
         ) \
         SELECT id, thread_id, at_ms, text, (SELECT COUNT(*) FROM f) FROM f \
         ORDER BY ts_rank(search, $1::text::tsquery) DESC, pos DESC LIMIT $3"
    )
}

fn search_hit(row: &Row) -> SearchHit {
    SearchHit {
        message_id: MessageId::from(row.get::<_, String>(0)),
        thread_id: ThreadId::from(row.get::<_, String>(1)),
        at_ms: row.get(2),
        text: row.get(3),
    }
}

fn thread_summary_row(row: &Row) -> ThreadSummary {
    ThreadSummary {
        thread_id: ThreadId::from(row.get::<_, String>(0)),
        last_at_ms: row.get(1),
        message_count: row.get(2),
        preview: row.get(3),
        last_agent_id: row.get::<_, Option<String>>(4).map(AgentId::from),
        kind: ThreadKind::Direct,
    }
}

const THREAD_MEMORY_COLUMNS: &str = "SELECT role_id, thread_id, source_updated_ms, generated_ms, status, slug, summary, \
     attempts, retry_after_ms FROM memory_thread_summaries";

fn thread_memory_row(row: &Row) -> ThreadMemory {
    ThreadMemory {
        role_id: RoleId::from(row.get::<_, String>(0).as_str()),
        thread_id: ThreadId::from(row.get::<_, String>(1)),
        source_updated_ms: row.get(2),
        generated_ms: row.get(3),
        status: MemoryStatus::parse(row.get(4)),
        slug: row.get(5),
        summary: row.get(6),
        attempts: to_u32(row.get(7)),
        retry_after_ms: row.get(8),
    }
}
