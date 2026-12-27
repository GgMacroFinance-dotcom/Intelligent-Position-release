//! SQLite 的读取：几条只读连接，查询放到 tokio 的阻塞线程池里跑。
//!
//! 按一组 id 查的，把 id 写成 JSON 数组交给 `json_each`：语句的写法不随个数变，能缓存，也走得到索引。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ip_core::{
    AgentId, Approval, ApprovalId, Attachment, AttachmentId, Message, MessageId, RoleId, Task, TaskId, ThreadId,
};
use rusqlite::{Connection, OptionalExtension, Params, Row, params, params_from_iter, types};
use serde::de::DeserializeOwned;
use tokio::sync::Semaphore;

use super::schema;
use crate::{
    Binding, Delivery, EngineSession, Envelope, Guard, MemoryNote, MemoryStatus, PlanRecord, RANK_WINDOW, Result,
    SearchHit, Seq, SessionUsage, StoreError, StoredEvent, ThreadFilter, ThreadKind, ThreadMemory, ThreadSummary,
    TurnRecord, TurnTotals, limit_param, segment, to_u32,
};

/// 最多几条读连接。个人电脑上同时读的不多，每条连接自带约 2 MB 的页缓存。
const MAX_READERS: usize = 4;

pub(crate) struct Reader {
    pool: Arc<ReadPool>,
}

struct ReadPool {
    path: PathBuf,
    /// 现在没人用的连接。用到时才开，用完放回来。
    idle: Mutex<Vec<Connection>>,
    permits: Arc<Semaphore>,
    /// 放在连接后面：连接都关了才轮到删测试用的临时目录。
    _guard: Option<Guard>,
}

impl ReadPool {
    fn with<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner).pop();
        let conn = match idle {
            Some(conn) => conn,
            None => schema::open_reader(&self.path)?,
        };
        let result = work(&conn);
        self.idle.lock().unwrap_or_else(PoisonError::into_inner).push(conn);
        result
    }
}

impl Reader {
    pub(super) fn new(path: &Path, guard: Option<Guard>) -> Self {
        Self {
            pool: Arc::new(ReadPool {
                path: path.to_path_buf(),
                idle: Mutex::default(),
                permits: Arc::new(Semaphore::new(MAX_READERS)),
                _guard: guard,
            }),
        }
    }

    /// 借一条读连接，在阻塞线程里做一次读取。
    pub(crate) async fn read<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let permit = self
            .pool
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| StoreError::Closed)?;
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || {
            // 许可跟着连接走：调用方中途不等了，这次读取照样做完再还。
            let _permit = permit;
            pool.with(work)
        })
        .await
        .map_err(|_| StoreError::Closed)?
    }

    pub(crate) async fn task_versioned(&self, id: &TaskId) -> Result<Option<(Task, Seq)>> {
        let id = id.to_string();
        self.read(move |c| {
            let row: Option<(String, Seq)> = query_opt(c, "SELECT json, seq FROM tasks WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            row.map(|(json, seq)| Ok((serde_json::from_str(&json)?, seq)))
                .transpose()
        })
        .await
    }

    pub(crate) async fn task(&self, id: &TaskId) -> Result<Option<Task>> {
        let id = id.to_string();
        self.read(move |c| json_opt(c, "SELECT json FROM tasks WHERE id = ?1", [id]))
            .await
    }

    pub(crate) async fn task_by_thread(&self, thread: &ThreadId) -> Result<Option<Task>> {
        let thread = thread.to_string();
        self.read(move |c| json_opt(c, TASK_BY_THREAD_SQL, [thread])).await
    }

    pub(crate) async fn tasks_from_thread(&self, origin: &ThreadId) -> Result<Vec<Task>> {
        let origin = origin.to_string();
        self.read(move |c| json_rows(c, TASKS_FROM_THREAD_SQL, [origin])).await
    }

    pub(crate) async fn tasks(&self, open_only: bool, limit: usize) -> Result<Vec<Task>> {
        let sql = if open_only {
            "SELECT json FROM tasks WHERE status NOT IN ('done', 'cancelled') ORDER BY updated_at_ms DESC LIMIT ?1"
        } else {
            "SELECT json FROM tasks ORDER BY updated_at_ms DESC LIMIT ?1"
        };
        self.read(move |c| json_rows(c, sql, [limit_param(limit)])).await
    }

    pub(crate) async fn setting(&self, key: &str) -> Result<Option<serde_json::Value>> {
        let key = key.to_owned();
        self.read(move |c| json_opt(c, "SELECT json FROM settings WHERE key = ?1", [key]))
            .await
    }

    pub(crate) async fn approvals(&self, pending_only: bool, limit: usize) -> Result<Vec<Approval>> {
        let sql = if pending_only {
            "SELECT json FROM approvals WHERE pending = 1 ORDER BY created_at_ms DESC LIMIT ?1"
        } else {
            "SELECT json FROM approvals ORDER BY created_at_ms DESC LIMIT ?1"
        };
        self.read(move |c| json_rows(c, sql, [limit_param(limit)])).await
    }

    pub(crate) async fn approval(&self, id: &ApprovalId) -> Result<Option<Approval>> {
        let id = id.to_string();
        self.read(move |c| json_opt(c, "SELECT json FROM approvals WHERE id = ?1", [id]))
            .await
    }

    /// 只在最近的 [`RANK_WINDOW`] 条命中里排相关度，和 PostgreSQL 一样；只搜一个对话时不限。
    pub(crate) async fn search(&self, query: &str, thread: Option<&ThreadId>, limit: usize) -> Result<Vec<SearchHit>> {
        let Some(matcher) = segment::fts_query(query) else {
            return Ok(Vec::new());
        };
        let thread = thread.map(ToString::to_string);
        self.read(move |c| {
            let limit = limit_param(limit);
            match thread {
                Some(thread) => query_rows(c, SEARCH_THREAD_SQL, params![matcher, limit, thread], search_hit),
                None => query_rows(c, SEARCH_SQL, params![matcher, limit, RANK_WINDOW], search_hit),
            }
        })
        .await
    }

    pub(crate) async fn thread_messages(
        &self,
        thread: &ThreadId,
        before_ms: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let thread = thread.to_string();
        self.read(move |c| {
            let mut messages: Vec<Message> = json_rows(
                c,
                THREAD_MESSAGES_SQL,
                params![thread, before_ms.unwrap_or(i64::MAX), limit_param(limit)],
            )?;
            messages.reverse();
            Ok(messages)
        })
        .await
    }

    pub(crate) async fn binding(&self, channel: &str, conversation: &str) -> Result<Option<Binding>> {
        let key = [channel.to_owned(), conversation.to_owned()];
        self.read(move |c| query_opt(c, BINDING_SQL, key, binding_row)).await
    }

    pub(crate) async fn binding_by_thread(&self, thread: &ThreadId) -> Result<Option<Binding>> {
        let thread = thread.to_string();
        self.read(move |c| {
            query_opt(
                c,
                "SELECT channel, conversation, thread_id, agent_id, requester, created_at_ms
                 FROM channel_bindings WHERE thread_id = ?1",
                [thread],
                binding_row,
            )
        })
        .await
    }

    pub(crate) async fn inbound_seen(&self, channel: &str, key: &str) -> Result<bool> {
        let key = [channel.to_owned(), key.to_owned()];
        self.read(move |c| {
            Ok(query_opt(
                c,
                "SELECT 1 FROM channel_inbox WHERE channel = ?1 AND dedupe_key = ?2",
                key,
                |_| Ok(()),
            )?
            .is_some())
        })
        .await
    }

    pub(crate) async fn pending_envelopes(&self, channel: &str, limit: usize) -> Result<Vec<Envelope>> {
        let channel = channel.to_owned();
        self.read(move |c| {
            query_rows(
                c,
                "SELECT id, payload, attempts FROM channel_envelopes
                 WHERE channel = ?1 AND state = 'pending' ORDER BY pos LIMIT ?2",
                params![channel, limit_param(limit)],
                |r| {
                    Ok(Envelope {
                        id: r.get(0)?,
                        payload: r.get(1)?,
                        attempts: to_u32(r.get(2)?),
                    })
                },
            )
        })
        .await
    }

    pub(crate) async fn delivery(&self, channel: &str, item: &str) -> Result<Option<Delivery>> {
        let key = [channel.to_owned(), item.to_owned()];
        self.read(move |c| {
            query_opt(
                c,
                "SELECT channel, item, conversation, external_ref, state, error, at_ms FROM channel_deliveries
                 WHERE channel = ?1 AND item = ?2",
                key,
                |r| {
                    Ok(Delivery {
                        channel: r.get(0)?,
                        item: r.get(1)?,
                        conversation: r.get(2)?,
                        external_ref: r.get(3)?,
                        sent: r.get_ref(4)?.as_str()? == "sent",
                        error: r.get(5)?,
                        at_ms: r.get(6)?,
                    })
                },
            )
        })
        .await
    }

    pub(crate) async fn cursor(&self, channel: &str) -> Result<Option<Seq>> {
        let channel = channel.to_owned();
        self.read(move |c| {
            query_opt(
                c,
                "SELECT seq FROM channel_cursors WHERE channel = ?1",
                [channel],
                |r| r.get(0),
            )
        })
        .await
    }

    pub(crate) async fn events_after(&self, after: Seq, limit: usize) -> Result<Vec<StoredEvent>> {
        self.read(move |c| {
            query_rows(
                c,
                "SELECT seq, kind, payload FROM events WHERE seq > ?1 ORDER BY seq LIMIT ?2",
                [after, limit_param(limit)],
                |r| {
                    Ok(StoredEvent {
                        seq: r.get(0)?,
                        kind: r.get(1)?,
                        payload: r.get(2)?,
                    })
                },
            )
        })
        .await
    }

    pub(crate) async fn attachment_texts(&self, ids: &[AttachmentId]) -> Result<HashMap<AttachmentId, String>> {
        let ids = id_list(ids.iter().map(AttachmentId::as_str))?;
        self.read(move |c| {
            query_rows(
                c,
                "SELECT id, text FROM attachments
                 WHERE id IN (SELECT value FROM json_each(?1)) AND text IS NOT NULL",
                [ids],
                |r| Ok((AttachmentId::from(r.get::<_, String>(0)?), r.get(1)?)),
            )
        })
        .await
        .map(HashMap::from_iter)
    }

    pub(crate) async fn deleted_attachments(&self, ids: &[AttachmentId]) -> Result<HashSet<AttachmentId>> {
        let ids = id_list(ids.iter().map(AttachmentId::as_str))?;
        self.read(move |c| {
            query_rows(
                c,
                "SELECT id FROM attachments
                 WHERE id IN (SELECT value FROM json_each(?1)) AND deleted_ms IS NOT NULL",
                [ids],
                |r| Ok(AttachmentId::from(r.get::<_, String>(0)?)),
            )
        })
        .await
        .map(HashSet::from_iter)
    }

    pub(crate) async fn attachment(&self, id: &AttachmentId) -> Result<Option<Attachment>> {
        let id = id.to_string();
        self.read(move |c| {
            query_opt(
                c,
                "SELECT id, name, mime, bytes FROM attachments WHERE id = ?1 AND deleted_ms IS NULL",
                [id],
                attachment_row,
            )
        })
        .await
    }

    pub(crate) async fn attachment_data(
        &self,
        ids: &[AttachmentId],
    ) -> Result<HashMap<AttachmentId, (Attachment, Vec<u8>)>> {
        let ids = id_list(ids.iter().map(AttachmentId::as_str))?;
        self.read(move |c| {
            query_rows(
                c,
                "SELECT id, name, mime, bytes, data FROM attachments
                 WHERE id IN (SELECT value FROM json_each(?1)) AND deleted_ms IS NULL",
                [ids],
                |r| {
                    let a = attachment_row(r)?;
                    Ok((a.id.clone(), (a, r.get(4)?)))
                },
            )
        })
        .await
        .map(HashMap::from_iter)
    }

    pub(crate) async fn plans_for_threads(&self, threads: &[ThreadId]) -> Result<HashMap<ThreadId, PlanRecord>> {
        let ids = id_list(threads.iter().map(ThreadId::as_str))?;
        self.read(move |c| {
            query_rows(
                c,
                "SELECT thread_id, agent_id, steps, explanation, created_ms, updated_ms, revisions, first_total, done_ms
                 FROM plans WHERE thread_id IN (SELECT value FROM json_each(?1))",
                [ids],
                |r| Ok(plan_row(r)),
            )?
            .into_iter()
            .map(|plan| plan.map(|p| (p.thread_id.clone(), p)))
            .collect()
        })
        .await
    }

    pub(crate) async fn turn_totals(&self, threads: &[ThreadId]) -> Result<HashMap<ThreadId, TurnTotals>> {
        let ids = id_list(threads.iter().map(ThreadId::as_str))?;
        self.read(move |c| {
            query_rows(c, TURN_TOTALS_SQL, [ids], |r| {
                let totals = TurnTotals {
                    turns: to_u32(r.get(1)?),
                    steps: to_u32(r.get(2)?),
                    active_ms: r.get::<_, i64>(3)?.max(0),
                    last_finished_ms: r.get(4)?,
                };
                Ok((ThreadId::from(r.get::<_, String>(0)?), totals))
            })
        })
        .await
        .map(HashMap::from_iter)
    }

    pub(crate) async fn turns_in_threads(&self, threads: &[ThreadId]) -> Result<Vec<TurnRecord>> {
        let ids = id_list(threads.iter().map(ThreadId::as_str))?;
        self.read(move |c| {
            query_rows(
                c,
                &format!(
                    "SELECT {TURN_COLUMNS} FROM turns WHERE thread_id IN (SELECT value FROM json_each(?1))
                     ORDER BY thread_id, started_ms, id"
                ),
                [ids],
                turn_row,
            )
        })
        .await
    }

    pub(crate) async fn recent_turns(&self, role: &RoleId, ok_only: bool, limit: usize) -> Result<Vec<TurnRecord>> {
        let role = role.to_string();
        self.read(move |c| {
            query_rows(
                c,
                &format!(
                    "SELECT {TURN_COLUMNS} FROM turns WHERE role_id = ?1 AND (ok OR NOT ?2)
                     ORDER BY finished_ms DESC, id DESC LIMIT ?3"
                ),
                params![role, ok_only, limit_param(limit)],
                turn_row,
            )
        })
        .await
    }

    pub(crate) async fn last_turns(&self, agents: &[AgentId]) -> Result<Vec<TurnRecord>> {
        let agents: Vec<String> = agents.iter().map(ToString::to_string).collect();
        self.read(move |c| {
            let sql = format!(
                "SELECT {TURN_COLUMNS} FROM turns WHERE agent_id = ?1 ORDER BY finished_ms DESC, id DESC LIMIT 1"
            );
            let mut out = Vec::with_capacity(agents.len());
            for agent in &agents {
                out.extend(query_opt(c, &sql, [agent], turn_row)?);
            }
            Ok(out)
        })
        .await
    }

    pub(crate) async fn turn_cost_since(&self, since_ms: i64) -> Result<HashMap<RoleId, f64>> {
        self.read(move |c| {
            query_rows(c, TURN_COST_SQL, [since_ms], |r| {
                Ok((RoleId::from(r.get::<_, String>(0)?), r.get(1)?))
            })
        })
        .await
        .map(HashMap::from_iter)
    }

    pub(crate) async fn done_tasks(&self, role: &RoleId, since_ms: i64, limit: usize) -> Result<Vec<Task>> {
        let role = role.to_string();
        self.read(move |c| json_rows(c, DONE_TASKS_SQL, params![role, since_ms, limit_param(limit)]))
            .await
    }

    pub(crate) async fn question_times(&self, threads: &[ThreadId]) -> Result<Vec<(ThreadId, i64)>> {
        let ids = id_list(threads.iter().map(ThreadId::as_str))?;
        self.read(move |c| {
            query_rows(c, QUESTION_TIMES_SQL, [ids], |r| {
                Ok((ThreadId::from(r.get::<_, String>(0)?), r.get(1)?))
            })
        })
        .await
    }

    pub(crate) async fn team_thread(&self, agent: &AgentId, thread: &ThreadId) -> Result<Option<serde_json::Value>> {
        let key = [agent.to_string(), thread.to_string()];
        self.read(move |c| {
            json_opt(
                c,
                "SELECT state FROM team_context_threads WHERE agent_id = ?1 AND thread_id = ?2",
                key,
            )
        })
        .await
    }

    pub(crate) async fn engine_session(&self, agent: &AgentId, thread: &ThreadId) -> Result<Option<EngineSession>> {
        let key = [agent.to_string(), thread.to_string()];
        self.read(move |c| {
            query_opt(
                c,
                "SELECT agent_id, thread_id, engine, session_id, last_message, updated_at_ms, used_prompt_tokens,
                        used_cached_tokens, used_cache_write_tokens, used_completion_tokens
                 FROM engine_sessions WHERE agent_id = ?1 AND thread_id = ?2",
                key,
                |r| {
                    Ok(EngineSession {
                        agent_id: AgentId::from(r.get::<_, String>(0)?),
                        thread_id: ThreadId::from(r.get::<_, String>(1)?),
                        engine: r.get(2)?,
                        session_id: r.get(3)?,
                        last_message: MessageId::from(r.get::<_, String>(4)?),
                        updated_at_ms: r.get(5)?,
                        used: SessionUsage {
                            prompt_tokens: to_u32(r.get(6)?),
                            cached_tokens: to_u32(r.get(7)?),
                            cache_write_tokens: to_u32(r.get(8)?),
                            completion_tokens: to_u32(r.get(9)?),
                        },
                    })
                },
            )
        })
        .await
    }

    pub(crate) async fn thread_memories_with_usage(
        &self,
        role: &RoleId,
        limit: usize,
    ) -> Result<Vec<(ThreadMemory, u32, Option<i64>)>> {
        let role = role.to_string();
        self.read(move |c| {
            query_rows(
                c,
                &format!(
                    "SELECT {THREAD_MEMORY_COLUMNS}, usage_count, last_usage_ms FROM memory_thread_summaries
                     WHERE role_id = ?1 AND summary IS NOT NULL AND status != 'empty'
                     ORDER BY generated_ms DESC, thread_id LIMIT ?2"
                ),
                params![role, limit_param(limit)],
                |r| Ok((thread_memory_row(r)?, to_u32(r.get(9)?), r.get(10)?)),
            )
        })
        .await
    }

    pub(crate) async fn memory_notes(&self, role: &RoleId, since_ms: i64, limit: usize) -> Result<Vec<MemoryNote>> {
        let role = role.to_string();
        self.read(move |c| {
            let mut notes = query_rows(
                c,
                "SELECT id, role_id, created_ms, thread_id, text, applied_ms FROM memory_notes
                 WHERE role_id = ?1 AND created_ms >= ?2 AND revoked_ms IS NULL
                 ORDER BY created_ms DESC, id DESC LIMIT ?3",
                params![role, since_ms, limit_param(limit)],
                |r| {
                    Ok(MemoryNote {
                        id: r.get(0)?,
                        role_id: RoleId::from(r.get::<_, String>(1)?),
                        created_ms: r.get(2)?,
                        thread_id: r.get::<_, Option<String>>(3)?.map(ThreadId::from),
                        text: r.get(4)?,
                        applied_ms: r.get(5)?,
                    })
                },
            )?;
            notes.reverse();
            Ok(notes)
        })
        .await
    }

    pub(crate) async fn revoked_memory_notes(&self, role: &RoleId) -> Result<Vec<(i64, String)>> {
        let role = role.to_string();
        self.read(move |c| {
            query_rows(
                c,
                "SELECT id, text FROM memory_notes WHERE role_id = ?1 AND revoked_ms IS NOT NULL
                 ORDER BY created_ms, id",
                [role],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .await
    }

    pub(crate) async fn pending_memory_note_count(&self, role: &RoleId) -> Result<usize> {
        let role = role.to_string();
        self.read(move |c| {
            let count: i64 = query_one(
                c,
                "SELECT COUNT(*) FROM memory_notes WHERE role_id = ?1 AND applied_ms IS NULL",
                [role],
            )?;
            Ok(usize::try_from(count).unwrap_or(0))
        })
        .await
    }

    pub(crate) async fn thread_memory_usage(
        &self,
        role: &RoleId,
        thread: &ThreadId,
    ) -> Result<Option<(u32, Option<i64>)>> {
        let key = [role.to_string(), thread.to_string()];
        self.read(move |c| {
            query_opt(
                c,
                "SELECT usage_count, last_usage_ms FROM memory_thread_summaries WHERE role_id = ?1 AND thread_id = ?2",
                key,
                |r| Ok((to_u32(r.get(0)?), r.get(1)?)),
            )
        })
        .await
    }

    pub(crate) async fn thread_memory(&self, role: &RoleId, thread: &ThreadId) -> Result<Option<ThreadMemory>> {
        let key = [role.to_string(), thread.to_string()];
        self.read(move |c| {
            query_opt(
                c,
                &format!(
                    "SELECT {THREAD_MEMORY_COLUMNS} FROM memory_thread_summaries WHERE role_id = ?1 AND thread_id = ?2"
                ),
                key,
                thread_memory_row,
            )
        })
        .await
    }

    pub(crate) async fn thread_memories(&self, role: &RoleId, limit: usize) -> Result<Vec<ThreadMemory>> {
        let role = role.to_string();
        self.read(move |c| {
            query_rows(
                c,
                &format!(
                    "SELECT {THREAD_MEMORY_COLUMNS} FROM memory_thread_summaries WHERE role_id = ?1 AND status = 'ok'
                     ORDER BY generated_ms DESC, thread_id LIMIT ?2"
                ),
                params![role, limit_param(limit)],
                thread_memory_row,
            )
        })
        .await
    }

    /// SQLite 的 `lower()` 只折叠 ASCII 字母，词也只转 ASCII 小写，和 PostgreSQL 那边的规则一样。
    pub(crate) async fn search_thread_memories(
        &self,
        role: &RoleId,
        terms: &[String],
        limit: usize,
    ) -> Result<Vec<ThreadMemory>> {
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql =
            format!("SELECT {THREAD_MEMORY_COLUMNS} FROM memory_thread_summaries WHERE role_id = ?1 AND status = 'ok'");
        for n in 3..terms.len() + 3 {
            sql.push_str(&format!(
                " AND (instr(lower(summary), ?{n}) > 0 OR instr(lower(slug), ?{n}) > 0)"
            ));
        }
        sql.push_str(" ORDER BY generated_ms DESC, thread_id LIMIT ?2");
        let mut values: Vec<types::Value> = vec![role.to_string().into(), limit_param(limit).into()];
        values.extend(terms.iter().map(|t| t.to_ascii_lowercase().into()));
        self.read(move |c| query_rows(c, &sql, params_from_iter(values), thread_memory_row))
            .await
    }

    pub(crate) async fn thread_memories_for_consolidation(
        &self,
        role: &RoleId,
        active_since_ms: i64,
        limit: usize,
    ) -> Result<Vec<ThreadMemory>> {
        let role = role.to_string();
        self.read(move |c| {
            query_rows(
                c,
                &format!(
                    "SELECT {THREAD_MEMORY_COLUMNS} FROM memory_thread_summaries
                     WHERE role_id = ?1 AND summary IS NOT NULL AND status != 'empty'
                       AND COALESCE(last_usage_ms, generated_ms) >= ?2
                     ORDER BY usage_count DESC, COALESCE(last_usage_ms, generated_ms) DESC, thread_id LIMIT ?3"
                ),
                params![role, active_since_ms, limit_param(limit)],
                thread_memory_row,
            )
        })
        .await
    }

    pub(crate) async fn threads_last_active_between(
        &self,
        from_ms: i64,
        until_ms: i64,
        limit: usize,
    ) -> Result<Vec<ThreadSummary>> {
        self.read(move |c| {
            query_rows(
                c,
                "SELECT id, last_at_ms, message_count, preview, last_agent_id FROM threads
                 WHERE last_at_ms BETWEEN ?1 AND ?2 ORDER BY last_at_ms DESC LIMIT ?3",
                [from_ms, until_ms, limit_param(limit)],
                thread_summary_row,
            )
        })
        .await
    }

    pub(crate) async fn threads_where(&self, limit: usize, filter: &ThreadFilter) -> Result<Vec<ThreadSummary>> {
        let agent = filter.agent.as_ref().map(ToString::to_string);
        let exclude = id_list(filter.exclude_agents.iter().map(AgentId::as_str))?;
        self.read(move |c| {
            query_rows(c, THREADS_WHERE_SQL, params![limit_param(limit), agent, exclude], |r| {
                let mut thread = thread_summary_row(r)?;
                if r.get(5)? {
                    thread.kind = ThreadKind::Task;
                }
                Ok(thread)
            })
        })
        .await
    }

    pub(crate) async fn last_seq(&self) -> Result<Seq> {
        self.read(|c| query_one(c, "SELECT COALESCE(MAX(seq), 0) FROM events", []))
            .await
    }

    /// 不靠统计信息选索引，什么都不用做。
    pub(crate) async fn analyze(&self) -> Result<()> {
        Ok(())
    }

    pub(crate) async fn size_bytes(&self) -> Result<i64> {
        self.read(|c| {
            query_one(
                c,
                "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
                [],
            )
        })
        .await
    }
}

pub(super) const TASK_BY_THREAD_SQL: &str = "SELECT json FROM tasks WHERE thread_id = ?1 LIMIT 1";
/// 连 `id` 的顺序也在索引里。
pub(super) const TASKS_FROM_THREAD_SQL: &str = "SELECT json FROM tasks WHERE origin_thread_id = ?1 ORDER BY id";
pub(super) const DONE_TASKS_SQL: &str = "SELECT json FROM tasks
     WHERE status = 'done' AND updated_at_ms >= ?2 AND role = ?1 ORDER BY updated_at_ms DESC LIMIT ?3";
pub(super) const QUESTION_TIMES_SQL: &str = "SELECT subject_thread_id, created_at_ms FROM approvals
     WHERE subject_thread_id IN (SELECT value FROM json_each(?1)) AND subject_kind = 'agent_question' ORDER BY 1, 2";
/// 加号让分组用不上 `turns_by_role` 的顺序，免得为了省一次排序去扫全部历史：只看 `?1` 之后的。
pub(super) const TURN_COST_SQL: &str =
    "SELECT role_id, SUM(cost_usd) FROM turns WHERE finished_ms >= ?1 GROUP BY +role_id";
pub(super) const TURN_TOTALS_SQL: &str = "SELECT thread_id, COUNT(*), SUM(steps), SUM(finished_ms - started_ms),
            MAX(finished_ms)
     FROM turns WHERE thread_id IN (SELECT value FROM json_each(?1)) GROUP BY thread_id";
pub(super) const THREAD_MESSAGES_SQL: &str = "SELECT json FROM messages WHERE thread_id = ?1 AND at_ms < ?2
     ORDER BY at_ms DESC, pos DESC LIMIT ?3";
pub(super) const THREADS_WHERE_SQL: &str = "SELECT id, last_at_ms, message_count, preview, last_agent_id,
            EXISTS (SELECT 1 FROM tasks t WHERE t.thread_id = threads.id)
     FROM threads
     WHERE (?2 IS NULL OR last_agent_id = ?2)
       AND (last_agent_id IS NULL OR last_agent_id NOT IN (SELECT value FROM json_each(?3)))
     ORDER BY last_at_ms DESC LIMIT ?1";
/// `?1` 查询、`?2` 返回几条、`?3` 排序窗口。FTS5 按 rowid 倒着取，凑够窗口就停。
/// bm25 越小越相关，相同时新的在前。
pub(super) const SEARCH_SQL: &str = "WITH f AS MATERIALIZED (
         SELECT rowid AS pos, bm25(messages_fts) AS rank FROM messages_fts
         WHERE messages_fts MATCH ?1 ORDER BY rowid DESC LIMIT ?3
     ), top AS MATERIALIZED (SELECT pos, rank FROM f ORDER BY rank, pos DESC LIMIT ?2)
     SELECT m.id, m.thread_id, m.at_ms, m.text FROM top CROSS JOIN messages m ON m.pos = top.pos
     ORDER BY top.rank, top.pos DESC";
/// `?1` 查询、`?2` 返回几条、`?3` 对话。
const SEARCH_THREAD_SQL: &str = "SELECT m.id, m.thread_id, m.at_ms, m.text
     FROM messages_fts CROSS JOIN messages m ON m.pos = messages_fts.rowid
     WHERE messages_fts MATCH ?1 AND m.thread_id = ?3
     ORDER BY bm25(messages_fts), m.pos DESC LIMIT ?2";
pub(super) const BINDING_SQL: &str = "SELECT channel, conversation, thread_id, agent_id, requester, created_at_ms
     FROM channel_bindings WHERE channel = ?1 AND conversation = ?2";
const TURN_COLUMNS: &str = "agent_id, role_id, thread_id, started_ms, finished_ms, steps, ok, cost_usd, error";
const THREAD_MEMORY_COLUMNS: &str =
    "role_id, thread_id, source_updated_ms, generated_ms, status, slug, summary, attempts, retry_after_ms";

fn query_rows<T>(
    c: &Connection,
    sql: &str,
    params: impl Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut statement = c.prepare_cached(sql)?;
    let rows = statement.query_map(params, map)?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn query_opt<T>(
    c: &Connection,
    sql: &str,
    params: impl Params,
    map: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Option<T>> {
    Ok(c.prepare_cached(sql)?.query_row(params, map).optional()?)
}

/// 只返回一行一个整数的查询。
fn query_one(c: &Connection, sql: &str, params: impl Params) -> Result<i64> {
    Ok(c.prepare_cached(sql)?.query_row(params, |r| r.get(0))?)
}

/// 只返回一列 JSON 的查询，反序列化成 `T`。
fn json_rows<T: DeserializeOwned>(c: &Connection, sql: &str, params: impl Params) -> Result<Vec<T>> {
    let mut statement = c.prepare_cached(sql)?;
    let mut rows = statement.query(params)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(from_json(row, 0)?);
    }
    Ok(out)
}

fn json_opt<T: DeserializeOwned>(c: &Connection, sql: &str, params: impl Params) -> Result<Option<T>> {
    query_opt(c, sql, params, |row| Ok(from_json(row, 0)))?.transpose()
}

/// 直接从 SQLite 的缓冲区解析，不先拷成 `String`。
fn from_json<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> Result<T> {
    let text = row.get_ref(column)?.as_str().map_err(rusqlite::Error::from)?;
    Ok(serde_json::from_str(text)?)
}

fn id_list<'a>(ids: impl Iterator<Item = &'a str>) -> Result<String> {
    Ok(serde_json::to_string(&ids.collect::<Vec<_>>())?)
}

pub(super) fn attachment_row(row: &Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: AttachmentId::from(row.get::<_, String>(0)?),
        name: row.get(1)?,
        mime: row.get(2)?,
        bytes: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
    })
}

pub(super) fn plan_row(row: &Row<'_>) -> Result<PlanRecord> {
    Ok(PlanRecord {
        thread_id: ThreadId::from(row.get::<_, String>(0)?),
        agent_id: AgentId::from(row.get::<_, String>(1)?),
        steps: from_json(row, 2)?,
        explanation: row.get(3)?,
        created_ms: row.get(4)?,
        updated_ms: row.get(5)?,
        revisions: to_u32(row.get(6)?),
        first_total: to_u32(row.get(7)?),
        done_ms: row.get(8)?,
    })
}

pub(super) fn binding_row(row: &Row<'_>) -> rusqlite::Result<Binding> {
    Ok(Binding {
        channel: row.get(0)?,
        conversation: row.get(1)?,
        thread_id: ThreadId::from(row.get::<_, String>(2)?),
        agent_id: row.get::<_, Option<String>>(3)?.map(AgentId::from),
        requester: row.get(4)?,
        created_at_ms: row.get(5)?,
    })
}

fn turn_row(row: &Row<'_>) -> rusqlite::Result<TurnRecord> {
    Ok(TurnRecord {
        agent_id: AgentId::from(row.get::<_, String>(0)?),
        role_id: RoleId::from(row.get::<_, String>(1)?),
        thread_id: ThreadId::from(row.get::<_, String>(2)?),
        started_ms: row.get(3)?,
        finished_ms: row.get(4)?,
        steps: to_u32(row.get(5)?),
        ok: row.get(6)?,
        cost_usd: row.get(7)?,
        error: row.get(8)?,
    })
}

fn search_hit(row: &Row<'_>) -> rusqlite::Result<SearchHit> {
    Ok(SearchHit {
        message_id: MessageId::from(row.get::<_, String>(0)?),
        thread_id: ThreadId::from(row.get::<_, String>(1)?),
        at_ms: row.get(2)?,
        text: row.get(3)?,
    })
}

fn thread_summary_row(row: &Row<'_>) -> rusqlite::Result<ThreadSummary> {
    Ok(ThreadSummary {
        thread_id: ThreadId::from(row.get::<_, String>(0)?),
        last_at_ms: row.get(1)?,
        message_count: row.get(2)?,
        preview: row.get(3)?,
        last_agent_id: row.get::<_, Option<String>>(4)?.map(AgentId::from),
        kind: ThreadKind::Direct,
    })
}

fn thread_memory_row(row: &Row<'_>) -> rusqlite::Result<ThreadMemory> {
    Ok(ThreadMemory {
        role_id: RoleId::from(row.get::<_, String>(0)?),
        thread_id: ThreadId::from(row.get::<_, String>(1)?),
        source_updated_ms: row.get(2)?,
        generated_ms: row.get(3)?,
        status: MemoryStatus::parse(row.get_ref(4)?.as_str()?),
        slug: row.get(5)?,
        summary: row.get(6)?,
        attempts: to_u32(row.get(7)?),
        retry_after_ms: row.get(8)?,
    })
}
