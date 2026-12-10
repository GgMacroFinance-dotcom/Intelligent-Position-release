//! 发消息、任务、审批这些需要跨运行时、存储、路由协作的操作。

use ip_core::{
    AgentId, Approval, ApprovalId, ApprovalOption, ApprovalState, ApprovalSubject, Author, COMPLETION_APPROVE,
    COMPLETION_REWORK, Notice, RoleId, Task, TaskId, TaskStatus, ThreadId, now_ms,
};
use ip_router::{Decision, RouteInput};
use ip_runtime::NewTask;
use ip_runtime::RuntimeEvent;

use crate::App;
use crate::protocol::SendResult;

/// 发一条消息。指定了员工就直接交给他；否则按路由规则分派，拿不准时建一张审批卡片等人选岗位。
pub async fn send(
    app: &App,
    agent_id: Option<AgentId>,
    thread_id: Option<ThreadId>,
    text: String,
    author: String,
) -> Result<SendResult, String> {
    send_with_attachments(app, agent_id, thread_id, text, Vec::new(), author).await
}

/// 同 [`send`]，消息带着已经上传的附件（D-51）。带了附件时文字可以为空。
pub async fn send_with_attachments(
    app: &App,
    agent_id: Option<AgentId>,
    thread_id: Option<ThreadId>,
    text: String,
    attachments: Vec<ip_core::Attachment>,
    author: String,
) -> Result<SendResult, String> {
    send_full(app, agent_id, thread_id, text, attachments, Author::human(author)).await
}

/// 同 [`send`]，作者由调用方给出：外部渠道来的人带着 `via`，路由规则 `from` 按它匹配（D-27）。
pub async fn send_as(
    app: &App,
    agent_id: Option<AgentId>,
    thread_id: Option<ThreadId>,
    text: String,
    human: Author,
) -> Result<SendResult, String> {
    send_full(app, agent_id, thread_id, text, Vec::new(), human).await
}

async fn send_full(
    app: &App,
    agent_id: Option<AgentId>,
    thread_id: Option<ThreadId>,
    text: String,
    attachments: Vec<ip_core::Attachment>,
    human: Author,
) -> Result<SendResult, String> {
    if text.trim().is_empty() && attachments.is_empty() {
        return Err("消息不能为空".into());
    }
    let (author, via) = match &human {
        Author::Human { name, via } => (name.clone(), via.as_ref().map(ip_core::Via::key)),
        _ => return Err("只有人能发消息".into()),
    };
    let rt = &app.runtime;
    let thread_id = thread_id.unwrap_or_default(); // 新对话：Default 生成新 id
    if let Some(agent) = agent_id {
        let message = rt
            .send_attached(&agent, thread_id, human, text, attachments, false)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(SendResult {
            message,
            agent_id: Some(agent),
            decision: None,
            approval_id: None,
        });
    }

    let decision = crate::routing::decide(
        app,
        RouteInput {
            text: &text,
            author: Some(&author),
            via: via.as_deref(),
        },
    )
    .await;
    match &decision {
        Decision::Routed {
            role, agent, escalate, ..
        } => {
            let agent = match agent {
                Some(a) => a.clone(),
                None => rt.least_busy(role).ok_or_else(|| format!("岗位 {role} 没有员工"))?,
            };
            let message = rt
                .send_attached(&agent, thread_id, human, text, attachments, *escalate)
                .await
                .map_err(|e| e.to_string())?;
            Ok(SendResult {
                message,
                agent_id: Some(agent),
                decision: Some(decision),
                approval_id: None,
            })
        }
        Decision::NeedsHuman { reason, suggested } => {
            let message = rt
                .post_attached(thread_id.clone(), human, text.clone(), attachments)
                .await
                .map_err(|e| e.to_string())?;
            let org = app.org();
            let roles: Vec<RoleId> = org.roles.iter().map(|r| r.id.clone()).collect();
            if roles.is_empty() {
                return Err("还没有任何岗位".into());
            }
            let options = org
                .roles
                .iter()
                .map(|r| ApprovalOption {
                    label: r.display_name().to_string(),
                    consequence: format!("交给{}岗位当前最空闲的员工处理", r.display_name()),
                })
                .collect();
            let approval = Approval {
                id: ApprovalId::new(),
                question: format!("这条消息交给哪个岗位？{}", excerpt(&text)),
                options,
                recommended: suggested
                    .as_ref()
                    .and_then(|s| org.roles.iter().position(|r| &r.id == s))
                    .map(|i| i as u32),
                reason: reason.clone(),
                subject: ApprovalSubject::RouteMessage {
                    message_id: message.id.clone(),
                    thread_id,
                    text,
                    roles,
                },
                state: ApprovalState::Pending,
                created_at_ms: now_ms(),
            };
            let approval_id = approval.id.clone();
            rt.open_approval(approval).await.map_err(|e| e.to_string())?;
            Ok(SendResult {
                message,
                agent_id: None,
                decision: Some(decision),
                approval_id: Some(approval_id),
            })
        }
    }
}

/// 卡片标题里引用的消息摘要。
fn excerpt(text: &str) -> String {
    let short: String = text.chars().take(40).collect();
    if short.len() < text.len() {
        format!("「{short}…」")
    } else {
        format!("「{short}」")
    }
}

pub async fn create_task(app: &App, new: NewTask, author: String) -> Result<Task, String> {
    app.runtime
        .create_task(new, Author::human(author))
        .await
        .map_err(|e| e.to_string())
}

/// 人改任务。等验收的任务改成 done 或 in_progress，等于在它的验收卡片上选通过或打回（D-41）；
/// 别的改法交给运行时，运行时会拒绝。
pub async fn update_task(app: &App, id: &TaskId, update: ip_runtime::TaskUpdate, by: String) -> Result<Task, String> {
    let rt = &app.runtime;
    let task = rt.store().task(id).await.map_err(|e| e.to_string())?;
    if let Some(task) = task
        && task.status == TaskStatus::PendingApproval
        && update.assignee.is_none()
        && let Some(status @ (TaskStatus::Done | TaskStatus::InProgress)) = update.status
    {
        let approved = status == TaskStatus::Done;
        let card = rt
            .store()
            .approvals(true, 500)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|a| matches!(&a.subject, ApprovalSubject::TaskCompletion { task_id, .. } if task_id == id));
        match card {
            Some(card) => {
                let choice = if approved {
                    COMPLETION_APPROVE
                } else {
                    COMPLETION_REWORK
                };
                resolve_approval(app, &card.id, choice, by, None).await?;
            }
            // 卡片不见了（比如手动清过库）：照样验收。
            None => {
                let agent = task.assignee.clone();
                review(app, id, agent.as_ref(), approved, &by, None).await?;
            }
        }
        return rt
            .store()
            .task(id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("找不到任务 {id}"));
    }
    rt.update_task(id, update, &Author::human(by))
        .await
        .map_err(|e| e.to_string())
}

/// 人验收一个等验收的任务：交给运行时结项或打回；通过后解除这位员工在星图上的轨道固定，
/// 让他回到按紧急度自动排轨（清单第 2 项，D-41）。
async fn review(
    app: &App,
    task_id: &TaskId,
    agent: Option<&AgentId>,
    approved: bool,
    by: &str,
    note: Option<&str>,
) -> Result<Task, String> {
    let task = app
        .runtime
        .review_task(task_id, approved, &Author::human(by), note)
        .await
        .map_err(|e| e.to_string())?;
    if approved && let Some(agent) = agent {
        let change = crate::protocol::OrbitPinChange {
            agent_id: agent.clone(),
            orbit_track: None,
            orbit_pinned_at: None,
        };
        if let Err(e) = crate::star_map::set(app, vec![change]).await {
            tracing::warn!(error = %e, agent = %agent, "验收通过后没能解除轨道固定");
        }
    }
    Ok(task)
}

/// 选定审批卡片。路由类卡片选定后把那条消息交给所选岗位最空闲的员工；
/// 员工提的问题选定后把结果写回对话，叫这位员工接着做；验收卡片选定后结项或打回（D-41），
/// `note` 是打回时要改的地方。
pub async fn resolve_approval(
    app: &App,
    id: &ApprovalId,
    choice: u32,
    by: String,
    note: Option<&str>,
) -> Result<Approval, String> {
    let rt = &app.runtime;
    let approval = rt
        .store()
        .resolve_approval(id, choice, by.clone())
        .await
        .map_err(|e| e.to_string())?;
    rt.publish(RuntimeEvent::ApprovalChanged {
        approval: approval.clone(),
    });
    let (thread_id, agent, note) = match &approval.subject {
        ApprovalSubject::RouteMessage {
            thread_id, roles, text, ..
        } => {
            let role = roles.get(choice as usize).ok_or("选项和岗位对不上")?;
            let agent = rt.least_busy(role).ok_or_else(|| format!("岗位 {role} 没有员工"))?;
            let note = format!("{by} 把这条消息交给了 {}（{}）", agent_name(app, &agent), role);
            // 这个对话绑定了外部会话、还没记员工的话，补上：之后会话里的消息都交给他（D-05）。
            if let Ok(Some(b)) = rt.store().binding_by_thread(thread_id).await
                && let Err(e) = rt.store().set_binding_agent(&b.channel, &b.conversation, &agent).await
            {
                tracing::warn!(error = %e, "没能把员工补进渠道绑定");
            }
            // 人的选择是最好的路由样本：生成一条规则草案，等人审核。失败不影响分派。
            let human = Author::human(by.clone());
            if let Err(e) = crate::rules::draft_from_override(app, text, role, &human).await {
                tracing::warn!(error = %e, "生成规则草案失败");
            }
            (thread_id, agent, note)
        }
        ApprovalSubject::AgentQuestion { agent_id, thread_id } => {
            let label = approval.options.get(choice as usize).map_or("", |o| o.label.as_str());
            let note = format!("{by} 回答了「{}」：选「{label}」", approval.question);
            (thread_id, agent_id.clone(), note)
        }
        ApprovalSubject::TaskCompletion { agent_id, task_id, .. } => {
            review(app, task_id, Some(agent_id), choice == COMPLETION_APPROVE, &by, note).await?;
            return Ok(approval);
        }
        // 高危操作（D-67）：叫醒停在那里等的一轮，它自己执行或不执行。那一轮已经不在了（叫停、超时、
        // 重启）时只在对话里记一句，不叫员工：操作没做，要做得重新发起，再问一次人。
        ApprovalSubject::ActionApproval { thread_id, tool, .. } => {
            if !rt.answer_action(&approval) {
                let label = approval.options.get(choice as usize).map_or("", |o| o.label.as_str());
                let text = format!("{by} 对「{tool}」选了「{label}」，但等它的那一轮已经结束，这个操作没有执行");
                rt.post_notice(thread_id.clone(), Notice::ApprovalAnswer, text)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            return Ok(approval);
        }
        ApprovalSubject::Question => return Ok(approval),
    };
    rt.post_notice(thread_id.clone(), Notice::ApprovalAnswer, note)
        .await
        .map_err(|e| e.to_string())?;
    rt.dispatch(&agent, thread_id.clone(), false)
        .await
        .map_err(|e| e.to_string())?;
    Ok(approval)
}

fn agent_name(app: &App, id: &AgentId) -> String {
    app.runtime
        .agents()
        .into_iter()
        .find(|a| &a.id == id)
        .map_or_else(|| id.to_string(), |a| a.name)
}
