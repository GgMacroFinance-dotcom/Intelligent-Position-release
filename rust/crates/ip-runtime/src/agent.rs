//! 单个数字员工的任务循环。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ip_core::{Agent, Author, Body, Message, MessageId, Notice, Role, ThreadId, now_ms};
use ip_models::{ChatMessage, ChatRequest, ModelError, StreamEvent, ToolCall, ToolSpec, Usage};
use ip_tools::{ToolOutput, Toolbox};
use tokio::sync::{mpsc, watch};

use crate::action_approval::{Decision, Rules};
use crate::engine::{ActionGate, BoxFuture, Engine, McpGrant, TurnContext, TurnSink};
use crate::gateway::{OrgTools, TURN_TOKEN_GRACE};
use crate::{AgentSetup, RuntimeEvent, Shared, StopRequest, Work, budget, handoff, memory, prompt, team};

pub(crate) struct Worker {
    shared: Arc<Shared>,
    agent: Agent,
    role: Role,
    toolbox: Option<Toolbox>,
    /// 组织、数据和外部 MCP 工具。
    org: OrgTools,
    /// 有引擎时每一轮交给它，不走内置循环。
    engine: Option<Arc<dyn Engine>>,
    /// 工具定义，和算它时 MCP 工具集的版本号。MCP 服务器在后台重连上之后版本号会变，
    /// 下一步重算；版本号不变时直接用缓存。
    tools: std::sync::Mutex<(u64, Vec<ToolSpec>)>,
    /// 与运行时共享的待办计数。
    pending: Arc<AtomicUsize>,
}

/// 查订阅主人时顺着派活链最多往上找几层（D-64）。
const MAX_ORIGIN_DEPTH: usize = 16;
/// 模型回复读到一半断了时，这一步最多重发几次。
pub(crate) const STREAM_RETRIES: u32 = 2;
/// 第 n 次重发前等 n 倍这么久。
const STREAM_RETRY_BACKOFF: std::time::Duration = std::time::Duration::from_secs(2);

/// 一轮失败的原因，写进对话作为系统消息，并通过 `TurnFailed` 通知。
#[derive(Debug, thiserror::Error)]
enum TurnError {
    #[error("{0}")]
    Model(String),
    /// 读模型回复读到一半断了（[`ip_models::ModelError::Interrupted`]），整个重发这一步还有机会。
    #[error("{0}")]
    Interrupted(String),
    #[error("存储错误：{0}")]
    Store(#[from] ip_store::StoreError),
    #[error("超过 {0} 步仍未完成，已停止")]
    TooManySteps(u32),
    #[error("{0}")]
    Budget(String),
    #[error("{0}")]
    Runtime(#[from] crate::RuntimeError),
    #[error("{0}")]
    Engine(String),
}

impl Worker {
    pub fn new(shared: Arc<Shared>, setup: AgentSetup, pending: Arc<AtomicUsize>) -> Self {
        let org = OrgTools::new(&shared.config, &setup);
        let version = mcp_version(&org);
        let tools = all_specs(setup.toolbox.as_ref(), &org, &setup.role);
        Self {
            shared,
            agent: setup.agent,
            role: setup.role,
            toolbox: setup.toolbox,
            org,
            engine: setup.engine,
            tools: std::sync::Mutex::new((version, tools)),
            pending,
        }
    }

    /// 这一步发给模型的工具定义。MCP 工具集变了（后台重连上一个服务器）才重算。
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let version = mcp_version(&self.org);
        let mut cached = self.tools.lock().unwrap_or_else(|p| p.into_inner());
        if cached.0 != version {
            *cached = (version, all_specs(self.toolbox.as_ref(), &self.org, &self.role));
        }
        cached.1.clone()
    }

    pub async fn run(
        self,
        mut inbox: mpsc::Receiver<Work>,
        mut stop: watch::Receiver<Option<StopRequest>>,
        mut paused: watch::Receiver<Option<String>>,
    ) {
        let mut batch: Vec<Work> = Vec::new();
        // 已经处理过的叫停请求（D-49）。`stop_agent` 只在员工手上有活时发请求；一批做完时把还没处理的也标成
        // 已处理（做完前一刻来的，已经没有要停的了），免得留到下一批把新来的活误停。
        let mut handled = 0u64;
        while let Some(first) = inbox.recv().await {
            // 忙的时候同一对话来了多条消息，合并成一轮处理（历史里已经包含它们）；任一条要求升级就升级。
            let mut received = 1;
            batch.push(first);
            while let Ok(more) = inbox.try_recv() {
                received += 1;
                match batch.iter_mut().find(|w| w.thread == more.thread) {
                    Some(w) => w.escalate |= more.escalate,
                    None => batch.push(more),
                }
            }
            // 叫停请求和这批工作一起到的（员工还没来得及开工）：照样清掉。
            let mut pending_stop = stop.borrow_and_update().clone().filter(|r| r.generation > handled);
            let mut works = std::mem::take(&mut batch).into_iter();
            while let Some(work) = works.next() {
                // 上一轮做完、这一轮还没开始时来的叫停：这一轮算没开始，一起清掉。
                if pending_stop.is_none() && stop.has_changed().unwrap_or(false) {
                    pending_stop = stop.borrow_and_update().clone().filter(|r| r.generation > handled);
                }
                let request = match pending_stop.take() {
                    Some(r) => Some((r, None)),
                    None => loop {
                        // 暂停着（D-57）：这一轮先不开始，等恢复；等的时候来了叫停，这一轮算没开始，一起清掉。
                        if let Some(r) = wait_while_paused(&mut paused, &mut stop, handled).await {
                            break Some((r, None));
                        }
                        tokio::select! {
                            () = self.turn(&work.thread, work.escalate) => break None,
                            Ok(()) = stop.changed() => {
                                let r = stop.borrow_and_update().clone();
                                break r.map(|r| (r, Some(work.thread.clone())));
                            }
                            by = became_paused(&mut paused) => {
                                // 做到一半被暂停：这一轮停下，恢复后从对话里接着重新做这一轮。
                                self.halted(Some(work.thread.clone()), Vec::new(), by, true).await;
                                self.shared.live.queue(&self.agent.id, &work.thread);
                            }
                        }
                    },
                };
                let Some((request, cancelled)) = request else { continue };
                handled = request.generation;
                // 还没开始的：这批剩下的，加上收件箱里已经到了的。
                let mut dropped: Vec<ThreadId> = Vec::new();
                let first_left = if cancelled.is_some() { None } else { Some(work) };
                for w in first_left.into_iter().chain(works.by_ref()) {
                    self.shared.live.unqueue(&self.agent.id, &w.thread);
                    dropped.push(w.thread);
                }
                while let Ok(w) = inbox.try_recv() {
                    received += 1;
                    self.shared.live.unqueue(&self.agent.id, &w.thread);
                    if !dropped.contains(&w.thread) && cancelled.as_ref() != Some(&w.thread) {
                        dropped.push(w.thread);
                    }
                }
                self.halted(cancelled, dropped, request.by, false).await;
            }
            self.pending.fetch_sub(received, Ordering::Relaxed);
            if let Some(r) = stop.borrow_and_update().as_ref() {
                handled = handled.max(r.generation);
            }
        }
    }

    /// 人叫停了（D-49），或暂停了（`paused`，D-57）：`thread` 是做到一半被停的那一轮（排着的被清掉时为空），
    /// `dropped` 是清掉的（暂停时没有）。停下的这一轮照样记一行轮次（不算成功），在对话里留一句，
    /// 发 `TurnCancelled`。任务的状态不动，交给人决定。
    async fn halted(&self, thread: Option<ThreadId>, dropped: Vec<ThreadId>, by: String, paused: bool) {
        let agent_id = self.agent.id.clone();
        tracing::info!(agent = %agent_id, ?thread, dropped = dropped.len(), %by, "叫停");
        let Some(thread) = thread.or_else(|| dropped.first().cloned()) else {
            return;
        };
        let ran = self.shared.live.finish(&agent_id);
        if let Some(run) = &ran {
            let record = ip_store::TurnRecord {
                agent_id: agent_id.clone(),
                role_id: self.role.id.clone(),
                thread_id: thread.clone(),
                started_ms: run.started_ms,
                finished_ms: now_ms().max(run.started_ms),
                steps: run.step,
                ok: false,
                cost_usd: 0.0,
                error: Some(if paused {
                    format!("被 {by} 暂停")
                } else {
                    format!("被 {by} 叫停")
                }),
            };
            if let Err(error) = self.shared.store.record_turn(record).await {
                tracing::warn!(agent = %agent_id, %error, "叫停的这一轮没记上");
            }
            let note = Message::notice(
                thread.clone(),
                Notice::TurnCancelled,
                if paused {
                    format!("{by} 暂停了 {}，这轮先停下，恢复后接着做。", self.agent.name)
                } else {
                    format!("{by} 叫停了 {} 的这轮工作。", self.agent.name)
                },
            );
            let _ = self.append(note).await;
        }
        let dropped: Vec<ThreadId> = dropped.into_iter().filter(|t| ran.is_some() || t != &thread).collect();
        // 停下之前做完的那几步已经记了账（D-52）：和正常结束一样，费用在结束事件之前推。
        if ran.is_some() {
            self.shared.publish_spend().await;
        }
        self.shared.emit(RuntimeEvent::TurnCancelled {
            agent_id,
            thread_id: thread,
            by,
            dropped,
            paused,
        });
    }

    async fn turn(&self, thread: &ThreadId, escalate: bool) {
        let agent_id = self.agent.id.clone();
        let started_ms = ip_core::now_ms();
        self.shared.live.start(&agent_id, thread, started_ms);
        self.shared.emit(RuntimeEvent::TurnStarted {
            agent_id: agent_id.clone(),
            thread_id: thread.clone(),
        });
        let mut usage = Usage::default();
        let mut cost_usd = 0.0;
        let began = std::time::Instant::now();
        let result = match &self.engine {
            Some(engine) => {
                self.engine_turn(engine.as_ref(), thread, &mut usage, &mut cost_usd)
                    .await
            }
            None => self.steps(thread, escalate, &mut usage, &mut cost_usd).await,
        };
        // 成功和失败的轮次都累计 token 用量；记不上只打日志，不影响这一轮的结果。
        if let Err(error) = self
            .shared
            .ledger
            .record_tokens(&self.shared.store, &self.role.id, usage)
            .await
        {
            tracing::warn!(agent = %agent_id, %error, "token 用量没记上");
        }
        // 按员工再记一份（D-53），只用来显示。
        if let Err(error) = self
            .shared
            .ledger
            .record_agent(&self.shared.store, &agent_id, cost_usd, usage)
            .await
        {
            tracing::warn!(agent = %agent_id, %error, "员工的费用没记上");
        }
        // 记一轮（估进度用），在发结束事件之前：客户端收到事件去拉进度时，这一轮已经在里面。
        let last = self.shared.live.finish(&agent_id);
        let record = ip_store::TurnRecord {
            agent_id: agent_id.clone(),
            role_id: self.role.id.clone(),
            thread_id: thread.clone(),
            started_ms,
            finished_ms: ip_core::now_ms().max(started_ms),
            steps: match &result {
                Ok(steps) => *steps,
                Err(_) => last.map_or(0, |r| r.step),
            },
            ok: result.is_ok(),
            cost_usd,
            error: result.as_ref().err().map(ToString::to_string),
        };
        if let Err(error) = self.shared.store.record_turn(record).await {
            tracing::warn!(agent = %agent_id, %error, "这一轮的记录没写上");
        }
        // 费用在结束事件之前推（D-52）：客户端收到结束事件时，今天的费用已经是新的。
        self.shared.publish_spend().await;
        match result {
            Ok(steps) => {
                let elapsed_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
                self.shared.emit(RuntimeEvent::TurnFinished {
                    agent_id,
                    thread_id: thread.clone(),
                    steps,
                    usage,
                    cost_usd,
                    elapsed_ms,
                });
            }
            Err(e) => {
                let error = e.to_string();
                tracing::warn!(agent = %agent_id, thread = %thread, %error, "一轮失败");
                let note = Message::notice(
                    thread.clone(),
                    Notice::TurnFailed,
                    format!("{} 的这轮工作失败：{error}", self.agent.name),
                );
                let _ = self.append(note).await;
                self.block_task(thread, &error).await;
                self.shared.emit(RuntimeEvent::TurnFailed {
                    agent_id,
                    thread_id: thread.clone(),
                    error,
                });
            }
        }
    }

    /// 这个对话是派给我的任务、而这一轮失败了：把任务标为受阻并写明原因，不让它一直挂着等结果。
    async fn block_task(&self, thread: &ThreadId, error: &str) {
        let task = match self.shared.store.task_by_thread(thread).await {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(e) => {
                tracing::warn!(error = %e, "查任务失败");
                return;
            }
        };
        if task.assignee.as_ref() != Some(&self.agent.id) {
            return;
        }
        let id = task.id;
        let reason = format!("{} 的工作中断：{error}", self.agent.name);
        // 只把 id 交过去：fail_task 重读最新的任务，确认负责人还是我再改（#111 第 1 条）。
        if let Err(e) = self.shared.fail_task(&id, &self.agent.id, reason).await {
            tracing::warn!(error = %e, task = %id, "没能把任务标为受阻");
        }
    }

    /// 返回调用模型的次数。
    async fn steps(
        &self,
        thread: &ThreadId,
        escalate: bool,
        usage: &mut Usage,
        cost: &mut f64,
    ) -> Result<u32, TurnError> {
        // 小兵可以换掉岗位的默认模型（D-50）；升级模型照旧用岗位的。
        // 岗位预算紧张时（D-55），只有协调员和重要度高的员工保留升级模型，其余退回默认模型。
        let default = self.agent.model.as_ref().unwrap_or(&self.role.model.default);
        // 退回默认模型时整轮挂着一条提示（D-62），这一轮结束丢掉。
        let mut _downgraded = None;
        let slot = match (&self.role.model.escalate, escalate) {
            (Some(big), true) => match self.escalate_downgrade().await? {
                None => big,
                Some(notice) => {
                    _downgraded = Some(notice);
                    default
                }
            },
            _ => default,
        };
        let endpoint_name = slot.split_once('/').map_or(slot.as_str(), |(e, _)| e).to_string();
        let (client, model) = self
            .shared
            .models
            .resolve(slot)
            .map_err(|e| TurnError::Model(e.to_string()))?;
        // 限流提示（D-62）里写端点名和并发上限。
        let endpoint = Endpoint {
            name: endpoint_name,
            capacity: client
                .max_concurrency()
                .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)),
        };
        // 端点有并发上限时，每次调模型先排队拿位置（D-47）。
        let gate = client.max_concurrency().map(|n| {
            let endpoint = slot.split_once('/').map_or(slot.as_str(), |(e, _)| e);
            self.shared.gates.get(endpoint, n)
        });
        let roster = self.shared.roster(&self.agent.id);
        let extras = self.extras().await;
        let max_steps = self.shared.config.max_steps.max(1);
        // 人发的附件（D-51）：一轮里取过的内容留着，下一步不再取。
        let mut files = prompt::Files {
            images: client.accepts_images(),
            ..prompt::Files::default()
        };
        // 团队上下文要看对话里的任务描述，第一步读出历史以后再拼系统提示词；一轮之内不变。
        let mut prompt_parts: Option<(String, team::TeamContext)> = None;

        for step in 1..=max_steps {
            self.shared.live.step(&self.agent.id, step);
            let mut history = self.load(thread).await?;
            if step == 1 {
                files.deleted = self.deleted_attachments(&history).await;
                files.paths = self.place_attachments(&history, &files.deleted).await;
            }
            self.fetch_files(&history, &mut files).await;
            if prompt_parts.is_none() {
                // 这一轮的更新说明（有的话）放在对话里现在最后一条消息后面，以后每轮都插在那里。
                let anchor = history.last().map(|m| m.id.clone());
                let team = self
                    .team_context(thread, team::task_text(&self.agent, &history), anchor.as_ref())
                    .await;
                team::save(&self.shared.store, &self.agent, thread, &team).await;
                let system = prompt::system_prompt(
                    &self.shared.config.org_prompt,
                    team.system.as_deref(),
                    &self.role,
                    &self.agent,
                    &roster,
                    &extras,
                );
                prompt_parts = Some((system, team));
            }
            let Some((system, team)) = &prompt_parts else {
                unreachable!("上面刚拼好")
            };
            let mut messages = self.build(system, team, &history, &files);
            self.check_budget().await?;
            let budget = self.shared.config.context_budget_chars;
            if budget > 0 && prompt::size_chars(&messages) > budget {
                let before = *usage;
                let permit = self.queue_for(gate.as_ref()).await;
                let compacted = self
                    .compact(&history, client.as_ref(), model, thread, usage, &endpoint)
                    .await;
                drop(permit);
                self.charge(slot, before, *usage, cost).await?;
                match compacted {
                    Ok(true) => {
                        history = self.load(thread).await?;
                        messages = self.build(system, team, &history, &files);
                    }
                    Ok(false) => {}
                    // 压缩失败不影响这一轮，照原样发；端点若拒绝过长的请求，会作为模型错误报出来。
                    Err(e) => tracing::warn!(agent = %self.agent.id, thread = %thread, error = %e, "上下文压缩失败"),
                }
            }
            let mut request = Some(ChatRequest::new(model, messages));

            // 回复读到一半断了：这一步作废重发，最多 STREAM_RETRIES 次。断掉的那次没有用量，不记花费；
            // 已经推给界面的文字片段留在草稿里，等这一步的消息写进对话时被替换。
            // 重发时照同一份对话重新拼请求，平时不多复制一份。
            let mut interrupted = 0;
            let (text, calls) = loop {
                let mut request = request
                    .take()
                    .unwrap_or_else(|| ChatRequest::new(model, self.build(system, team, &history, &files)));
                request.tools = self.tool_specs();
                let before = *usage;
                let permit = self.queue_for(gate.as_ref()).await;
                let streamed = self.stream(client.stream(request), thread, usage, &endpoint).await;
                drop(permit);
                self.charge(slot, before, *usage, cost).await?;
                match streamed {
                    Err(TurnError::Interrupted(error)) if interrupted < STREAM_RETRIES => {
                        interrupted += 1;
                        tracing::warn!(agent = %self.agent.id, thread = %thread, step, attempt = interrupted, %error, "模型回复读到一半断了，重发这一步");
                        tokio::time::sleep(STREAM_RETRY_BACKOFF * interrupted).await;
                    }
                    other => break other?,
                }
            };
            if !text.is_empty() {
                self.append(self.message(thread, Body::text(text))).await?;
            }
            if calls.is_empty() {
                return Ok(step);
            }
            for call in &calls {
                let input = prompt::arguments_value(&call.arguments);
                let body = Body::ToolCall {
                    call_id: call.id.clone(),
                    name: call.name.clone(),
                    input,
                };
                self.append(self.message(thread, body)).await?;
            }
            for call in calls {
                let out = self.call_tool(thread, &call).await;
                let body = Body::ToolResult {
                    call_id: call.id,
                    ok: out.ok,
                    output: out.output,
                };
                self.append(self.message(thread, body)).await?;
            }
        }
        Err(TurnError::TooManySteps(max_steps))
    }

    /// 在端点的队伍里拿一个位置（D-47）；端点不限并发时不用排。
    async fn queue_for(&self, gate: Option<&Arc<crate::gate::Gate>>) -> Option<crate::gate::Permit> {
        match gate {
            Some(gate) => Some(gate.acquire(&self.agent.id, self.role.coordinator).await),
            None => None,
        }
    }

    /// 依次交给组织工具、数据工具、MCP、工作目录工具；谁认得这个名字谁执行。
    async fn call_tool(&self, thread: &ThreadId, call: &ToolCall) -> ToolOutput {
        let (name, args) = (call.name.as_str(), call.arguments.as_str());
        // 配成要先问人的操作（D-67）：停在这里等人批准，拒绝或超时就不执行。桌面版的 shell 另有一条关不掉的规则。
        let args_value = prompt::arguments_value(args);
        let decision = match &self.toolbox {
            Some(toolbox) if name == "shell" && self.shared.config.shell_guard => {
                self.shared.check_shell(&self.agent, thread, toolbox, &args_value).await
            }
            _ => self.shared.check_action(&self.agent, thread, name, &args_value).await,
        };
        if let crate::action_approval::Decision::Denied { reason } = decision {
            return crate::action_approval::denied(&reason);
        }
        if let Some(out) = self.org.call(&self.shared, &self.agent, thread, name, args).await {
            return out;
        }
        match &self.toolbox {
            Some(tb) => tb.call(name, args).await,
            None => ToolOutput::err(format!("没有工具 {name}")),
        }
    }

    async fn load(&self, thread: &ThreadId) -> Result<Vec<Message>, TurnError> {
        Ok(self
            .shared
            .store
            .thread_messages(thread, None, self.shared.config.history_limit)
            .await?)
    }

    /// 有工作目录的员工：把对话里人发的附件放进工作目录（D-58），回附件 id → 相对路径。没有工作目录时为空。
    /// 对话里（最近一次摘要之后）人发的附件，哪些已经被管理员删掉了（D-61）。查不了时当作都还在。
    async fn deleted_attachments(&self, history: &[Message]) -> std::collections::HashSet<ip_core::AttachmentId> {
        let ids: Vec<_> = prompt::recent_attachments(history).into_iter().map(|a| a.id).collect();
        if ids.is_empty() {
            return Default::default();
        }
        match self.shared.store.deleted_attachments(&ids).await {
            Ok(deleted) => deleted,
            Err(e) => {
                tracing::warn!(agent = %self.agent.id, error = %e, "查附件删没删失败，这一轮当作都还在");
                Default::default()
            }
        }
    }

    /// 删掉了的附件（D-61）不放。
    async fn place_attachments(
        &self,
        history: &[Message],
        deleted: &std::collections::HashSet<ip_core::AttachmentId>,
    ) -> std::collections::HashMap<ip_core::AttachmentId, String> {
        let Some(workspace) = self.toolbox.as_ref().map(Toolbox::workspace) else {
            return Default::default();
        };
        let attachments: Vec<_> = prompt::recent_attachments(history)
            .into_iter()
            .filter(|a| !deleted.contains(&a.id))
            .collect();
        if attachments.is_empty() {
            return Default::default();
        }
        let store = &self.shared.store;
        crate::attachment_files::place(workspace, &attachments, |ids| async move {
            match store.attachment_data(&ids).await {
                Ok(found) => found.into_iter().map(|(id, (_, data))| (id, data)).collect(),
                Err(e) => {
                    tracing::warn!(agent = %self.agent.id, error = %e, "读附件失败，这一轮不放进工作目录");
                    Default::default()
                }
            }
        })
        .await
    }

    /// 取这一轮要交给模型的附件内容（D-51）和 PDF、Word 转出来的文字（D-56）：只取还没取过的。
    /// 取不到时只记日志，附件那里写一句“读不出来”。
    async fn fetch_files(&self, history: &[Message], files: &mut prompt::Files) {
        let missing: Vec<_> = prompt::wanted_attachments(history, files.images)
            .into_iter()
            .filter(|id| !files.data.contains_key(id))
            .collect();
        if !missing.is_empty() {
            match self.shared.store.attachment_data(&missing).await {
                Ok(found) => files.data.extend(found.into_iter().map(|(id, (_, data))| (id, data))),
                Err(e) => tracing::warn!(agent = %self.agent.id, error = %e, "读附件失败，这一轮附件只写名字"),
            }
        }
        // 没转出字的文档查一次就记下，一轮里不再查。
        let documents: Vec<_> = prompt::wanted_documents(history)
            .into_iter()
            .filter(|id| !files.texts.contains_key(id) && !files.no_text.contains(id))
            .collect();
        if !documents.is_empty() {
            match self.shared.store.attachment_texts(&documents).await {
                Ok(found) => {
                    files
                        .no_text
                        .extend(documents.into_iter().filter(|id| !found.contains_key(id)));
                    files.texts.extend(found);
                }
                Err(e) => tracing::warn!(agent = %self.agent.id, error = %e, "读附件的文字失败，这一轮只写名字"),
            }
        }
    }

    /// 系统提示词、对话开头的团队上下文（有的话），然后是历史；团队上下文的更新说明插在历史里各自的位置。
    fn build(
        &self,
        system: &str,
        team: &team::TeamContext,
        history: &[Message],
        files: &prompt::Files,
    ) -> Vec<ChatMessage> {
        let mut messages = Vec::with_capacity(history.len() + team.updates.len() + 2);
        messages.push(ChatMessage::System {
            content: system.to_string(),
        });
        if let Some(opening) = &team.opening {
            messages.push(ChatMessage::user(opening.clone()));
        }
        messages.extend(prompt::history_with_notes(
            &self.agent,
            history,
            self.shared.config.utc_offset_minutes,
            files,
            &team.notes(),
        ));
        messages
    }

    /// 这一轮的团队上下文；岗位没接时是空的。`anchor` 见 [`team::fetch`]。
    async fn team_context(
        &self,
        thread: &ThreadId,
        task: Option<String>,
        anchor: Option<&MessageId>,
    ) -> team::TeamContext {
        let source = match &self.org.team_local {
            Some(local) => team::Source::Local(local),
            None => team::Source::Mcp(self.org.mcp.as_deref()),
        };
        team::fetch(
            source,
            &self.shared.store,
            &self.shared.config.team_context,
            &self.shared.team_openings,
            &self.agent,
            thread,
            task,
            &self.role.description,
            anchor,
        )
        .await
    }

    /// 这个岗位的决策者笔记和岗位记忆摘要。读不出来时不带，这一轮照常进行。
    async fn extras(&self) -> memory::Extras {
        match memory::load(&self.shared.store, &self.shared.config.memory, &self.role.id).await {
            Ok(extras) => extras,
            Err(e) => {
                tracing::warn!(agent = %self.agent.id, error = %e, "读决策者笔记和岗位记忆失败，这一轮不带");
                memory::Extras::default()
            }
        }
    }

    /// 把较早的一段对话交给模型写成摘要，存成一条 `Summary` 消息。
    /// 保留最近约一半预算的原文；没有可压缩的内容时返回 `false`。
    async fn compact(
        &self,
        history: &[Message],
        client: &dyn ip_models::ModelClient,
        model: &str,
        thread: &ThreadId,
        usage: &mut Usage,
        endpoint: &Endpoint,
    ) -> Result<bool, TurnError> {
        let Some(range) = prompt::compaction_range(history, self.shared.config.context_budget_chars / 2) else {
            return Ok(false);
        };
        let covers_through = history[range.end - 1].id.clone();
        let mut request = ChatRequest::new(
            model,
            vec![
                ChatMessage::System {
                    content: prompt::SUMMARY_PROMPT.into(),
                },
                ChatMessage::user(prompt::transcript(
                    prompt::latest_summary(history).map(|(t, _)| t),
                    &history[range],
                    self.shared.config.utc_offset_minutes,
                )),
            ],
        );
        request.tools = Vec::new();
        let (text, _) = self.collect(client.stream(request), usage, endpoint).await?;
        let text = text.trim();
        if text.is_empty() {
            return Err(TurnError::Model("模型返回了空摘要".into()));
        }
        let summary = Message {
            id: MessageId::new(),
            thread_id: thread.clone(),
            at_ms: now_ms(),
            author: Author::System,
            body: Body::Summary {
                text: text.to_string(),
                covers_through,
            },
            notice: None,
        };
        self.append(summary).await?;
        Ok(true)
    }

    /// 这一轮要升级时能不能用升级模型（D-55）：岗位没设预算、或今天还没用到 [`budget::TIGHT_SHARE`] 时都能；
    /// 紧张了只有协调员和人调的重要度不低于 [`budget::KEEP_ESCALATE_IMPORTANCE`] 的能。保得住时为 `None`；
    /// 退回默认模型时回一条提示（D-62），这一轮结束丢掉它就清掉。
    async fn escalate_downgrade(&self) -> Result<Option<crate::notices::NoticeGuard>, TurnError> {
        let Some(limit) = self.role.budget_per_day_usd.filter(|l| *l > 0.0) else {
            return Ok(None);
        };
        let spent = self.shared.ledger.spent(&self.shared.store, &self.role.id).await?;
        if !budget::is_tight(spent, limit) {
            return Ok(None);
        }
        let importance = self
            .shared
            .importance
            .manual(&self.agent.id)
            .unwrap_or(ip_core::DEFAULT_IMPORTANCE);
        if budget::keeps_escalate(self.role.coordinator, importance) {
            return Ok(None);
        }
        tracing::info!(agent = %self.agent.id, spent, limit, importance, "岗位预算紧张，这一轮退回默认模型");
        let spec = crate::notices::NoticeSpec {
            kind: crate::gate::ContentionKind::BudgetDowngrade,
            key: self.role.id.to_string(),
            title: self.role.display_name().to_string(),
            capacity: 0,
            budget: Some(crate::gate::RoleBudget {
                role_id: self.role.id.clone(),
                spent_usd: spent,
                limit_usd: limit,
            }),
        };
        let reason = format!(
            "这一轮要升级，但岗位预算紧张、重要度 {:.0}% 不到 {:.0}%，用默认模型",
            100.0 * importance,
            100.0 * budget::KEEP_ESCALATE_IMPORTANCE
        );
        Ok(Some(self.shared.notice(spec, &self.agent.id, reason)))
    }

    /// 岗位设了每日预算且今天已用满时，不再调用模型；推一次岗位预算用满的反馈（D-55）。
    /// 又能调了（换日、调高了预算），清掉这个岗位用满的反馈。
    async fn check_budget(&self) -> Result<(), TurnError> {
        let Some(limit) = self.role.budget_per_day_usd else {
            self.shared.budget_available(&self.role.id);
            return Ok(());
        };
        let spent = self.shared.ledger.spent(&self.shared.store, &self.role.id).await?;
        if spent < limit {
            self.shared.budget_available(&self.role.id);
        } else {
            crate::budget_cap::capped(&self.shared, &self.role, spent, limit);
            return Err(TurnError::Budget(format!(
                "岗位 {} 今天的模型费用已达上限 ${limit:.2}（已用 ${spent:.4}），UTC 0 点后恢复；急用可调高 budget_per_day_usd",
                self.role.display_name()
            )));
        }
        Ok(())
    }

    /// 按价格把一次调用的用量记到岗位账上。
    async fn charge(&self, model: &str, before: Usage, after: Usage, cost: &mut f64) -> Result<(), TurnError> {
        let Some(price) = self.shared.models.price(model) else {
            return Ok(());
        };
        let delta = Usage {
            prompt_tokens: after.prompt_tokens - before.prompt_tokens,
            completion_tokens: after.completion_tokens - before.completion_tokens,
            cached_tokens: after.cached_tokens - before.cached_tokens,
            cache_write_tokens: after.cache_write_tokens - before.cache_write_tokens,
        };
        let usd = price.cost(&delta);
        *cost += usd;
        self.shared
            .ledger
            .charge(&self.shared.store, &self.role.id, usd)
            .await?;
        Ok(())
    }

    /// 端点限流了（D-62）：第一次列进这个端点的提示，再来就换一句原因；丢掉守卫时拿掉。
    fn rate_limited(
        &self,
        notice: &mut Option<crate::notices::NoticeGuard>,
        endpoint: &Endpoint,
        wait_ms: u64,
        attempt: u32,
    ) {
        let reason = format!(
            "端点限流了，{:.0} 秒后第 {attempt} 次重试",
            (wait_ms as f64 / 1000.0).ceil()
        );
        match notice {
            Some(n) => n.update(reason),
            None => {
                let spec = crate::notices::NoticeSpec {
                    kind: crate::gate::ContentionKind::RateLimited,
                    key: endpoint.name.clone(),
                    title: endpoint.name.clone(),
                    capacity: endpoint.capacity,
                    budget: None,
                };
                *notice = Some(self.shared.notice(spec, &self.agent.id, reason));
            }
        }
    }

    /// 读完一次模型输出，不广播（压缩用）。
    async fn collect(
        &self,
        mut rx: ip_models::EventStream,
        usage: &mut Usage,
        endpoint: &Endpoint,
    ) -> Result<(String, Vec<ToolCall>), TurnError> {
        let mut text = String::new();
        let mut calls = Vec::new();
        let mut limited = None;
        while let Some(event) = rx.recv().await {
            match event.map_err(|e| TurnError::Model(e.to_string()))? {
                StreamEvent::RateLimited { wait_ms, attempt } => {
                    self.rate_limited(&mut limited, endpoint, wait_ms, attempt)
                }
                StreamEvent::TextDelta(delta) => text.push_str(&delta),
                StreamEvent::ToolCall(call) => calls.push(call),
                StreamEvent::Done { usage: u, .. } => {
                    add_usage(usage, u);
                    return Ok((text, calls));
                }
            }
        }
        Err(TurnError::Model("模型输出意外中断".into()))
    }

    /// 读完一次模型输出，边读边广播文字片段。
    async fn stream(
        &self,
        mut rx: ip_models::EventStream,
        thread: &ThreadId,
        usage: &mut Usage,
        endpoint: &Endpoint,
    ) -> Result<(String, Vec<ToolCall>), TurnError> {
        let mut text = String::new();
        let mut calls = Vec::new();
        // 限流的提示挂到这次调用结束（拿到回复、出错、被叫停都算）。
        let mut limited = None;
        while let Some(event) = rx.recv().await {
            match event.map_err(|e| match e {
                ModelError::Interrupted(_) => TurnError::Interrupted(e.to_string()),
                e => TurnError::Model(e.to_string()),
            })? {
                StreamEvent::RateLimited { wait_ms, attempt } => {
                    self.rate_limited(&mut limited, endpoint, wait_ms, attempt)
                }
                StreamEvent::TextDelta(delta) => {
                    text.push_str(&delta);
                    self.shared.emit(RuntimeEvent::Delta {
                        agent_id: self.agent.id.clone(),
                        thread_id: thread.clone(),
                        text: delta,
                    });
                }
                StreamEvent::ToolCall(call) => calls.push(call),
                StreamEvent::Done { usage: u, .. } => {
                    add_usage(usage, u);
                    return Ok((text, calls));
                }
            }
        }
        Err(TurnError::Model("模型输出意外中断".into()))
    }

    /// 把这一轮交给外部引擎（`docs/ip/m2-spec.md` D-20 到 D-25）。返回引擎报告的步数。
    ///
    /// 只把上一轮之后的新消息交给引擎（不含引擎自己写的），引擎靠自己的会话记住之前的内容。
    /// 引擎没见过员工之前做的事（换了引擎，或中间有内置循环做过）时，先交一份交接摘要（D-66）。
    /// 已交给引擎的位置记在引擎会话表里，只在这一轮成功后前移：失败的一轮下次会重新交一遍。
    async fn engine_turn(
        &self,
        engine: &dyn Engine,
        thread: &ThreadId,
        usage: &mut Usage,
        cost: &mut f64,
    ) -> Result<u32, TurnError> {
        self.check_budget().await?;
        let store = &self.shared.store;
        let session = store
            .engine_session(&self.agent.id, thread)
            .await?
            .filter(|s| s.engine == engine.session_kind());
        let history = self.load(thread).await?;
        if let Some(owners) = engine.owners() {
            self.check_owner(thread, &history, owners).await?;
        }
        let start = session
            .as_ref()
            .and_then(|s| history.iter().position(|m| m.id == s.last_message))
            .map_or(0, |i| i + 1);
        let me = Author::Agent {
            agent_id: self.agent.id.clone(),
        };
        // 引擎没见过的员工自己的消息（D-66）：没有会话时是全部；有会话时是会话上次保存之后写的，
        // 那些是别的执行方（内置循环）替这位员工做的。引擎自己上一轮写的都早于会话的保存时刻。
        let since = session.as_ref().map(|s| s.updated_at_ms);
        let unseen = |m: &Message| since.is_none_or(|t| m.at_ms > t);
        let earlier: Vec<&Message> = history[start..]
            .iter()
            .filter(|m| (m.author == me || matches!(m.body, Body::Summary { .. })) && unseen(m))
            .collect();
        // 新消息：别人写的文字，加上引擎没见过的员工自己的回复，按原来的先后。
        let fresh: Vec<Message> = history[start..]
            .iter()
            .filter(|m| matches!(m.body, Body::Text { .. }) && (m.author != me || unseen(m)))
            .cloned()
            .collect();
        let Some(last_seen) = history.last().map(|m| m.id.clone()) else {
            return Ok(0);
        };
        if fresh.is_empty() {
            return Ok(0);
        }
        let mut input = prompt::transcript(None, &fresh, self.shared.config.utc_offset_minutes);
        if handoff::needed(&self.agent.id, &earlier) {
            let plan = store
                .plans_for_threads(std::slice::from_ref(thread))
                .await?
                .remove(thread);
            if let Some(summary) = handoff::summary(&self.agent.id, &earlier, plan.as_ref()) {
                tracing::info!(
                    agent = %self.agent.id,
                    thread = %thread,
                    engine = engine.session_kind(),
                    chars = summary.chars().count(),
                    "换了执行方，交给引擎一份交接摘要"
                );
                input = format!("{summary}\n{input}");
            }
        }
        // 人发的附件放进工作目录，告诉引擎在哪（D-58）。
        let deleted = self.deleted_attachments(&history).await;
        let placed = self.place_attachments(&history, &deleted).await;
        input.push_str(&prompt::placed_note(&fresh, &placed));
        let roster = self.shared.roster(&self.agent.id);
        let extras = self.extras().await;
        let team = self
            .team_context(thread, team::task_text(&self.agent, &history), None)
            .await;
        // 引擎靠自己的会话记住之前的内容：团队上下文的开头只在第一轮交给它，放在新消息前面；
        // 对话中途的更新说明接在这一轮的新消息后面。
        if session.is_none()
            && let Some(opening) = &team.opening
        {
            input = format!("{opening}\n\n{input}");
        }
        if let Some(update) = &team.update {
            input = format!("{input}\n\n{update}");
        }
        let system = prompt::system_prompt(
            &self.shared.config.org_prompt,
            team.system.as_deref(),
            &self.role,
            &self.agent,
            &roster,
            &extras,
        );
        let url = self.shared.mcp_url.read().unwrap_or_else(|p| p.into_inner()).clone();
        let mcp = url.map(|url| McpGrant {
            url,
            token: self
                .shared
                .grants
                .issue(&self.agent.id, thread, engine.turn_timeout() + TURN_TOKEN_GRACE),
        });
        let sink = EngineSink { worker: self, thread };
        let rules = self.shared.config.action_approvals.rules_for(&self.role.id);
        let gate = (!rules.is_empty()).then_some(EngineGate {
            worker: self,
            thread,
            rules,
        });
        let report = engine
            .turn(TurnContext {
                agent: &self.agent,
                role: &self.role,
                thread,
                workspace: self.toolbox.as_ref().map(Toolbox::workspace),
                session: session.as_ref().map(|s| s.session_id.as_str()),
                session_usage: session.as_ref().map_or_else(Usage::default, |s| Usage {
                    prompt_tokens: s.used.prompt_tokens,
                    cached_tokens: s.used.cached_tokens,
                    cache_write_tokens: s.used.cache_write_tokens,
                    completion_tokens: s.used.completion_tokens,
                }),
                system_prompt: &system,
                input: &input,
                approval_prompt: (mcp.is_some()
                    && !self.shared.config.action_approvals.rules_for(&self.role.id).is_empty())
                .then(|| self.shared.config.action_approvals.timeout()),
                mcp: mcp.clone(),
                actions: gate.as_ref().map(|g| g as &dyn ActionGate),
                sink: &sink,
            })
            .await;
        if let Some(grant) = &mcp {
            self.shared.grants.end(&grant.token, TURN_TOKEN_GRACE);
        }
        add_usage(usage, Some(report.usage));
        *cost += report.cost_usd;
        self.shared.ledger.charge(store, &self.role.id, report.cost_usd).await?;
        // 会话的累计用量：引擎这一轮没报就沿用已存的。
        let used = report.session_usage.map_or_else(
            || session.as_ref().map(|s| s.used).unwrap_or_default(),
            |u| ip_store::SessionUsage {
                prompt_tokens: u.prompt_tokens,
                cached_tokens: u.cached_tokens,
                cache_write_tokens: u.cache_write_tokens,
                completion_tokens: u.completion_tokens,
            },
        );
        if let Some(error) = report.error {
            // 失败的一轮不前移 `last_message`（下次重新交一遍），但已经记过账的用量要存下来：
            // 续接时引擎报的是累计值，不存的话下一轮会把这一轮的用量再记一次。
            if let Some(s) = session.filter(|s| s.used != used) {
                store
                    .put_engine_session(ip_store::EngineSession {
                        used,
                        updated_at_ms: now_ms(),
                        ..s
                    })
                    .await?;
            }
            return Err(TurnError::Engine(error));
        }
        // 这一轮交给引擎成功了，手上的条目才算数；失败的一轮下次重新取，更新说明再说一遍。
        team::save(store, &self.agent, thread, &team).await;
        if let Some(session_id) = report.session_id.or(session.map(|s| s.session_id)) {
            store
                .put_engine_session(ip_store::EngineSession {
                    agent_id: self.agent.id.clone(),
                    thread_id: thread.clone(),
                    engine: engine.session_kind().to_string(),
                    session_id,
                    last_message: last_seen,
                    updated_at_ms: now_ms(),
                    used,
                })
                .await?;
        }
        Ok(report.steps.max(1))
    }

    /// 用部署主人的订阅跑的引擎只为主人工作（D-64）：这个对话，以及顺着任务的 `origin_thread_id`
    /// 往上找到的派活对话里，人写的消息都得是主人写的。控制台的人一律算主人，外部渠道的人要在 `owners` 里；
    /// 员工和系统（定时任务）写的不算。只看每个对话最近 `history_limit` 条。
    async fn check_owner(&self, thread: &ThreadId, history: &[Message], owners: &[String]) -> Result<(), TurnError> {
        let stranger = |messages: &[Message]| {
            messages.iter().find_map(|m| match &m.author {
                Author::Human { name, via: Some(via) } if !owners.contains(&via.key()) => Some(name.clone()),
                _ => None,
            })
        };
        let refuse = |name: String| {
            TurnError::Engine(format!(
                "这位员工用的是部署主人的订阅，按官方规定只能为主人本人工作；这件事有 {name} 参与，不能用订阅来做。\
                 请改由主人发起，或者给这个岗位换成 API key（auth: api_key）"
            ))
        };
        if let Some(name) = stranger(history) {
            return Err(refuse(name));
        }
        let mut seen = vec![thread.clone()];
        while seen.len() <= MAX_ORIGIN_DEPTH {
            let current = seen.last().cloned().unwrap_or_else(|| thread.clone());
            let Some(origin) = self
                .shared
                .store
                .task_by_thread(&current)
                .await?
                .and_then(|t| t.origin_thread_id)
            else {
                break;
            };
            if seen.contains(&origin) {
                break;
            }
            if let Some(name) = stranger(&self.load(&origin).await?) {
                return Err(refuse(name));
            }
            seen.push(origin);
        }
        Ok(())
    }

    fn message(&self, thread: &ThreadId, body: Body) -> Message {
        Message {
            id: MessageId::new(),
            thread_id: thread.clone(),
            at_ms: now_ms(),
            author: Author::Agent {
                agent_id: self.agent.id.clone(),
            },
            body,
            notice: None,
        }
    }

    async fn append(&self, message: Message) -> Result<(), TurnError> {
        self.shared.store.append_message(message.clone()).await?;
        self.shared.emit(RuntimeEvent::Message { message });
        Ok(())
    }
}

fn add_usage(total: &mut Usage, u: Option<Usage>) {
    if let Some(u) = u {
        total.prompt_tokens += u.prompt_tokens;
        total.completion_tokens += u.completion_tokens;
        total.cached_tokens += u.cached_tokens;
        total.cache_write_tokens += u.cache_write_tokens;
    }
}

/// 引擎写回对话的通道：以这位员工的名义写消息，和内置循环写的一样会被存储和广播。
struct EngineSink<'a> {
    worker: &'a Worker,
    thread: &'a ThreadId,
}

impl TurnSink for EngineSink<'_> {
    fn append(&self, body: Body) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.worker
                .append(self.worker.message(self.thread, body))
                .await
                .map_err(|e| e.to_string())
        })
    }
}

/// 引擎自己发起的操作先问人（D-67，backlog E-20）：按这个岗位的规则比对，对上的发卡片，卡片挂在这个对话上。
struct EngineGate<'a> {
    worker: &'a Worker,
    thread: &'a ThreadId,
    rules: Rules,
}

impl ActionGate for EngineGate<'_> {
    fn needs(&self, tool: &str, args: &serde_json::Value) -> bool {
        self.rules.matches(tool, args)
    }

    fn ask<'a>(&'a self, tool: &'a str, args: &'a serde_json::Value) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            match self
                .worker
                .shared
                .ask_action(&self.worker.agent, self.thread, tool, args)
                .await
            {
                Decision::Approved { by } => Ok(by),
                Decision::Denied { reason } => Err(reason),
            }
        })
    }
}

/// 内置工具（shell、文件）加组织、数据、MCP 工具。
fn all_specs(toolbox: Option<&Toolbox>, org: &OrgTools, role: &Role) -> Vec<ToolSpec> {
    let mut tools = toolbox.map(Toolbox::specs).unwrap_or_default();
    tools.extend(org.specs(&role.id));
    tools
}

fn mcp_version(org: &OrgTools) -> u64 {
    org.mcp.as_ref().map_or(0, |hub| hub.version())
}

/// 暂停着时等到恢复（D-57）。等的时候来了新的叫停请求就返回它（这一轮算没开始）；没暂停时马上返回 `None`。
async fn wait_while_paused(
    paused: &mut watch::Receiver<Option<String>>,
    stop: &mut watch::Receiver<Option<StopRequest>>,
    handled: u64,
) -> Option<StopRequest> {
    loop {
        if paused.borrow_and_update().is_none() {
            return None;
        }
        // 先看叫停：叫停后马上恢复，两个一起到时算叫停（这一轮清掉），不算恢复。
        tokio::select! {
            biased;
            Ok(()) = stop.changed() => {
                if let Some(r) = stop.borrow_and_update().clone().filter(|r| r.generation > handled) {
                    return Some(r);
                }
            }
            changed = paused.changed() => {
                if changed.is_err() {
                    return None;
                }
            }
        }
    }
}

/// 等到被暂停（D-57），返回谁暂停的。员工被拿掉、发送端没了时一直等下去（这一轮照常做完）。
async fn became_paused(paused: &mut watch::Receiver<Option<String>>) -> String {
    loop {
        if let Some(by) = paused.borrow_and_update().clone() {
            return by;
        }
        if paused.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// 这一轮用的模型端点：名字和并发上限（限流提示用，D-62）。
struct Endpoint {
    name: String,
    capacity: u32,
}
