//! 任务与审批卡片：人通过服务接口、员工通过工具，走的是同一套校验和事件。

use std::collections::{BTreeMap, HashMap};

use ip_core::{
    Agent, AgentId, Approval, ApprovalId, ApprovalOption, ApprovalState, ApprovalSubject, Author, Message, Notice,
    Role, RoleId, Task, TaskId, TaskStatus, ThreadId, now_ms,
};

use crate::{RuntimeError, RuntimeEvent, Shared};

/// 运行时知道的岗位和员工，只用来校验指派。不含收件箱，员工任务可以放心持有。
#[derive(Default)]
pub(crate) struct Directory {
    pub roles: HashMap<RoleId, Role>,
    pub agents: BTreeMap<AgentId, Agent>,
}

/// 新建任务的参数。
#[derive(Clone, Debug, Default)]
pub struct NewTask {
    pub title: String,
    pub description: String,
    pub role: Option<RoleId>,
    pub assignee: Option<AgentId>,
    /// 负责人做事的对话；不给时有负责人就新开一个。
    pub thread_id: Option<ThreadId>,
    /// 派活的对话，任务结束时结果写回这里。
    pub origin_thread_id: Option<ThreadId>,
    pub due_ms: Option<i64>,
    /// 做完要人验收（D-41）。负责人的岗位配了 `approve_completion` 时不给也要。
    pub needs_approval: bool,
}

/// 修改任务的参数；都不给时只刷新更新时间。
#[derive(Clone, Debug, Default)]
pub struct TaskUpdate {
    pub status: Option<TaskStatus>,
    pub assignee: Option<AgentId>,
    /// 交回的结果或受阻原因。
    pub result: Option<String>,
    /// 改标题（D-48，人在任务页改；员工的 `update_task` 工具不带）。
    pub title: Option<String>,
    /// 改截止时间（D-48）：`Some(Some(t))` 设成 t，`Some(None)` 清掉，`None` 不动。
    pub due_ms: Option<Option<i64>>,
}

impl Shared {
    /// 同事名单，写进系统提示词，让员工知道任务可以派给谁（带标题，没有可列的人时是空的）。
    /// 按 id 排序，名单不变时提示词前缀不变。组长的名单末尾单列麾下小兵，小兵只看得到自己的组长（D-50）。
    /// 协调岗位的员工看到的名单里，人在星图上调过重要度的同事后面写上重要度（取整到 10%，
    /// 小改动不让提示词前缀失效，D-47）。
    pub(crate) fn roster(&self, me: &AgentId) -> String {
        let dir = self.directory();
        let mine = dir.agents.get(me);
        // 小兵（D-50）不派活给同事，只看得到自己的组长。
        if let Some(lead) = mine.and_then(|a| a.lead.as_ref()) {
            return match dir.agents.get(lead) {
                Some(l) => format!("# 你的组长\n- {}（id: {}）\n", l.name, l.id),
                None => String::new(),
            };
        }
        let coordinator = mine.and_then(|a| dir.roles.get(&a.role)).is_some_and(|r| r.coordinator);
        let mut s = String::new();
        let mut any_importance = false;
        // 别人麾下的小兵不列：他们只接自己组长和人派的活。
        for a in dir.agents.values().filter(|a| &a.id != me && !a.is_sub_agent()) {
            let role = dir.roles.get(&a.role).map_or(a.role.as_str(), |r| r.display_name());
            let importance = match coordinator.then(|| self.importance.manual(&a.id)).flatten() {
                Some(v) => {
                    any_importance = true;
                    format!("，重要度 {}%", importance_tenth(v))
                }
                None => String::new(),
            };
            s.push_str(&format!("- {}（id: {}，岗位：{}{}）\n", a.name, a.id, role, importance));
        }
        if any_importance {
            s.push_str(&format!(
                "重要度是人在星图上给同事定的：几件事同时要做时，先照顾重要度高的同事手上的事；没写的按 {}%。\n",
                importance_tenth(ip_core::DEFAULT_IMPORTANCE)
            ));
        }
        if !s.is_empty() {
            s.insert_str(0, "# 同事\n可以用 create_task 把任务派给他们：\n");
        }
        let subs: Vec<&Agent> = dir.agents.values().filter(|a| a.lead.as_ref() == Some(me)).collect();
        if !subs.is_empty() {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(
                "# 你麾下的小兵\n只有你和人能给他们派活。活能拆开时，用 create_task 指定负责人派给专项对口的小兵：\n",
            );
            for a in subs {
                match a.specialty.as_deref().map(str::trim).filter(|x| !x.is_empty()) {
                    Some(sp) => s.push_str(&format!("- {}（id: {}，专项：{}）\n", a.name, a.id, sp)),
                    None => s.push_str(&format!("- {}（id: {}）\n", a.name, a.id)),
                }
            }
        }
        s
    }

    fn directory(&self) -> std::sync::RwLockReadGuard<'_, Directory> {
        self.directory.read().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) async fn create_task(&self, new: NewTask, created_by: Author) -> Result<Task, RuntimeError> {
        let title = new.title.trim();
        if title.is_empty() {
            return Err(RuntimeError::Invalid("任务标题不能为空".into()));
        }
        let (role, assignee) = self.check_assignment(new.role, new.assignee)?;
        self.check_sub_agent(&created_by, assignee.as_ref())?;
        if let (Author::Agent { agent_id }, Some(a)) = (&created_by, &assignee)
            && agent_id == a
        {
            return Err(RuntimeError::Invalid("不能把任务派给自己，直接做就行".into()));
        }
        let depth = match &new.origin_thread_id {
            Some(origin) => self
                .store
                .task_by_thread(origin)
                .await?
                .map_or(1, |parent| parent.depth + 1),
            None => 1,
        };
        let max = self.config.max_delegation_depth.max(1);
        if depth > max {
            return Err(RuntimeError::Invalid(format!(
                "委派已经到第 {max} 层，不能再往下派；请自己完成，或把任务设为 blocked 说明原因"
            )));
        }
        let thread_id = new.thread_id.or_else(|| assignee.as_ref().map(|_| ThreadId::new()));
        let needs_approval = new.needs_approval || self.role_approves(role.as_ref());
        let now = now_ms();
        let task = Task {
            id: TaskId::new(),
            title: title.to_string(),
            description: new.description,
            status: TaskStatus::Open,
            role,
            assignee,
            thread_id,
            origin_thread_id: new.origin_thread_id,
            result: None,
            depth,
            created_by,
            created_at_ms: now,
            updated_at_ms: now,
            due_ms: new.due_ms,
            blocked_since_ms: None,
            needs_approval,
        };
        let task = self.save_task(task).await?;
        self.hand_over(&task).await?;
        Ok(task)
    }

    /// `by` 是改任务的人或员工，用来避免把消息回报给改的人自己。
    ///
    /// 读改写按版本条件写入（#111 第 1 条）：两边同时改同一个任务时，后写的一方重读最新的任务、
    /// 重新检查再改，不会整行盖掉对方刚写的；“是不是第一次结束”也按真正写进去的那一版算，
    /// 同一次结束只回报一次。
    pub(crate) async fn update_task(&self, id: &TaskId, update: TaskUpdate, by: &Author) -> Result<Task, RuntimeError> {
        let (task, (was_closed, reassigned, review)) = self
            .modify_task(id, |mut task| {
                if task.status == TaskStatus::PendingApproval {
                    return Err(RuntimeError::Invalid(format!(
                        "任务「{}」已交给人验收，等人在验收卡片上通过或打回；在那之前不能改",
                        task.title
                    )));
                }
                if update.status == Some(TaskStatus::PendingApproval) {
                    return Err(RuntimeError::Invalid(
                        "pending_approval 由系统在交回要验收的任务时设置，不能直接设；做完请设为 done".into(),
                    ));
                }
                let was_closed = finished(task.status);
                // 要验收的任务由员工交回 done：先等人验收。人直接设 done 就是验收了。
                let submitted = update.status == Some(TaskStatus::Done)
                    && !task.status.is_closed()
                    && !matches!(by, Author::Human { .. });
                let reassigned = update.assignee.is_some() && update.assignee != task.assignee;
                if let Some(s) = update.status {
                    task.status = s;
                }
                if let Some(r) = update.result.as_deref().filter(|r| !r.trim().is_empty()) {
                    task.result = Some(r.trim().to_string());
                }
                if let Some(title) = &update.title {
                    let title = title.trim();
                    if title.is_empty() {
                        return Err(RuntimeError::Invalid("任务标题不能为空".into()));
                    }
                    task.title = title.to_string();
                }
                if let Some(due) = update.due_ms {
                    task.due_ms = due;
                }
                if reassigned {
                    // 换负责人时岗位跟着负责人走。
                    let (role, assignee) = self.check_assignment(None, update.assignee.clone())?;
                    self.check_sub_agent(by, assignee.as_ref())?;
                    task.needs_approval |= self.role_approves(role.as_ref());
                    task.role = role;
                    task.assignee = assignee;
                    if task.thread_id.is_none() {
                        task.thread_id = Some(ThreadId::new());
                    }
                }
                let review = submitted && task.needs_approval;
                if review {
                    task.status = TaskStatus::PendingApproval;
                }
                task.updated_at_ms = now_ms();
                Ok(Some((task, (was_closed, reassigned, review))))
            })
            .await?
            .ok_or_else(|| RuntimeError::Invalid(format!("找不到任务 {id}")))?;
        if reassigned {
            self.hand_over(&task).await?;
        }
        if review {
            self.ask_for_review(&task, by).await?;
        } else if !was_closed && finished(task.status) {
            self.report_back(&task, by, true).await?;
        }
        Ok(task)
    }

    /// 人验收一个等验收的任务（D-41）。通过：结项，结果回报派活的对话；打回：退回进行中，
    /// 把 `note`（要改什么）写进负责人的对话，叫他接着改。验收卡片由调用方选定。
    pub(crate) async fn review_task(
        &self,
        id: &TaskId,
        approved: bool,
        by: &Author,
        note: Option<&str>,
    ) -> Result<Task, RuntimeError> {
        // 两个人同时点同一张验收卡片：只有先写进去的那次算数，另一次重读后看到已经不在等验收。
        let (task, ()) = self
            .modify_task(id, |mut task| {
                if task.status != TaskStatus::PendingApproval {
                    return Err(RuntimeError::Invalid(format!("任务「{}」不在等验收", task.title)));
                }
                task.status = if approved {
                    TaskStatus::Done
                } else {
                    TaskStatus::InProgress
                };
                task.updated_at_ms = now_ms();
                Ok(Some((task, ())))
            })
            .await?
            .ok_or_else(|| RuntimeError::Invalid(format!("找不到任务 {id}")))?;
        let note = note.map(str::trim).filter(|n| !n.is_empty());
        let who = self.author_name(by);
        let Some(thread) = task.thread_id.clone() else {
            if approved {
                self.report_back(&task, by, true).await?;
            }
            return Ok(task);
        };
        if approved {
            let mut text = format!("{who} 验收通过了任务「{}」。", task.title);
            if let Some(n) = note {
                text.push_str(&format!("\n意见：{n}"));
            }
            self.post(Message::notice(thread, Notice::ApprovalAnswer, text)).await?;
            self.report_back(&task, by, true).await?;
        } else {
            let mut text = format!("{who} 验收没通过，任务「{}」（id: {}）打回修改。", task.title, task.id);
            match note {
                Some(n) => text.push_str(&format!("\n要改的：{n}")),
                None => text.push_str("\n没写要改什么：先用 ask_human 问清楚，再改。"),
            }
            text.push_str("\n改好后照旧用 update_task 设为 done，把新的结论写进 result。");
            self.post(Message::notice(thread.clone(), Notice::ApprovalAnswer, text))
                .await?;
            if let Some(assignee) = &task.assignee {
                self.dispatch(assignee, thread, false).await?;
            }
        }
        Ok(task)
    }

    /// 要验收的任务交回了：发一张验收卡片，交回的结论放在卡片的说明里。
    async fn ask_for_review(&self, task: &Task, by: &Author) -> Result<(), RuntimeError> {
        let agent_id = match (&task.assignee, by) {
            (Some(a), _) => a.clone(),
            (None, Author::Agent { agent_id }) => agent_id.clone(),
            (None, _) => return Ok(()),
        };
        let who = self.agent_name(&agent_id);
        let approval = Approval {
            id: ApprovalId::new(),
            question: format!("验收 {who} 交回的任务「{}」", task.title),
            options: vec![
                ApprovalOption {
                    label: "通过".into(),
                    consequence: "任务结项，结果回报给派活的人".into(),
                },
                ApprovalOption {
                    label: "打回修改".into(),
                    consequence: "任务退回进行中，叫负责人按你的意见接着改".into(),
                },
            ],
            recommended: None,
            reason: task.result.clone().unwrap_or_default(),
            subject: ApprovalSubject::TaskCompletion {
                agent_id,
                task_id: task.id.clone(),
                thread_id: task.thread_id.clone(),
            },
            state: ApprovalState::Pending,
            created_at_ms: now_ms(),
        };
        self.open_approval(approval).await?;
        Ok(())
    }

    /// 这个岗位的任务要不要人验收。
    fn role_approves(&self, role: Option<&RoleId>) -> bool {
        role.is_some_and(|r| self.directory().roles.get(r).is_some_and(|r| r.approve_completion))
    }

    /// 把任务说明写进负责人的对话，并通知负责人开工。
    async fn hand_over(&self, task: &Task) -> Result<(), RuntimeError> {
        let (Some(assignee), Some(thread)) = (&task.assignee, &task.thread_id) else {
            return Ok(());
        };
        let mut text = format!(
            "你被分派了任务「{}」（id: {}），派活人：{}。",
            task.title,
            task.id,
            self.author_name(&task.created_by)
        );
        if !task.description.trim().is_empty() {
            text.push_str(&format!("\n说明：{}", task.description.trim()));
        }
        text.push_str(
            "\n开始时用 update_task 设为 in_progress；做完设为 done，并把结论写进 result；\
             做不下去设为 blocked，在 result 里写明缺什么。",
        );
        if task.needs_approval {
            text.push_str("\n这个任务做完要人验收：设为 done 后交给人审批，通过才算结项；打回时会告诉你要改什么。");
        }
        self.post(Message::notice(thread.clone(), Notice::TaskBrief, text))
            .await?;
        self.dispatch(assignee, thread.clone(), false).await
    }

    /// 负责人这一轮失败了（费用用满、模型出错、步数超限）：任务标为受阻，原因写回派活的对话。
    /// 不叫回派活的员工：重新派活多半还会失败，自动重试会一圈圈地花钱，交给人处理。
    /// 按 id 重读最新的任务再改（#111 第 1 条）：这期间人把任务改派给了别人、或者已经有了结论，就不动它。
    pub(crate) async fn fail_task(&self, id: &TaskId, agent: &AgentId, reason: String) -> Result<(), RuntimeError> {
        let changed = self
            .modify_task(id, |mut task| {
                // 已经交给人验收的不改：结论已经交了，等人的决定。
                if task.assignee.as_ref() != Some(agent)
                    || finished(task.status)
                    || task.status == TaskStatus::PendingApproval
                {
                    return Ok(None);
                }
                task.status = TaskStatus::Blocked;
                task.result = Some(reason.clone());
                task.updated_at_ms = now_ms();
                Ok(Some((task, ())))
            })
            .await?;
        match changed {
            Some((task, ())) => self.report_back(&task, &Author::System, false).await,
            None => Ok(()),
        }
    }

    /// 任务结束（完成、受阻、取消）时把结果写回派活的对话；派活的是员工、且 `wake` 时叫他回来接着做。
    async fn report_back(&self, task: &Task, by: &Author, wake: bool) -> Result<(), RuntimeError> {
        let Some(origin) = &task.origin_thread_id else {
            return Ok(());
        };
        let who = task
            .assignee
            .as_ref()
            .map_or_else(|| "负责人".to_string(), |a| self.agent_name(a));
        let verb = match task.status {
            TaskStatus::Done => "已完成",
            TaskStatus::Blocked => "受阻",
            _ => "已取消",
        };
        let mut text = format!("任务「{}」（id: {}）{verb}，负责人：{who}。", task.title, task.id);
        if task.needs_approval && task.status == TaskStatus::Done {
            text.push_str(&format!("{} 验收通过。", self.author_name(by)));
        }
        if let Some(r) = &task.result {
            text.push_str(&format!("\n结果：{r}"));
        }
        // 同一个对话里同一人派出的其他任务还在做时，先只记下结果，等最后一个有结果再叫回派活人，
        // 免得协调员每收到一个结果就调一次模型。受阻要人处理，立即叫回。
        let pending = self
            .store
            .tasks_from_thread(origin)
            .await?
            .into_iter()
            .filter(|t| t.id != task.id && t.created_by == task.created_by && !finished(t.status))
            .count();
        let wait = pending > 0 && task.status != TaskStatus::Blocked;
        if wait {
            text.push_str(&format!("\n还有 {pending} 个任务在进行，全部有结果后再一起处理。"));
        }
        if !wake {
            text.push_str("\n负责人这轮工作中断，需要人处理：解决原因后在任务页改派或重新派活。");
        }
        self.post(Message::notice(origin.clone(), Notice::TaskReport, text))
            .await?;
        if let Author::Agent { agent_id } = &task.created_by
            && by != &task.created_by
            && wake
            && !wait
        {
            self.dispatch(agent_id, origin.clone(), false).await?;
        }
        Ok(())
    }

    fn agent_name(&self, id: &AgentId) -> String {
        self.directory()
            .agents
            .get(id)
            .map_or_else(|| id.to_string(), |a| a.name.clone())
    }

    fn author_name(&self, a: &Author) -> String {
        match a {
            Author::Human { name, .. } => name.clone(),
            Author::Agent { agent_id } => self.agent_name(agent_id),
            Author::System => "系统".into(),
        }
    }

    /// 存一张新的审批卡片并广播。
    pub(crate) async fn open_approval(&self, approval: Approval) -> Result<Approval, RuntimeError> {
        if approval.options.is_empty() {
            return Err(RuntimeError::Invalid("审批卡片至少要有一个选项".into()));
        }
        if approval
            .recommended
            .is_some_and(|r| r as usize >= approval.options.len())
        {
            return Err(RuntimeError::Invalid("推荐项超出了选项范围".into()));
        }
        self.store.put_approval(approval.clone()).await?;
        self.emit(RuntimeEvent::ApprovalChanged {
            approval: approval.clone(),
        });
        Ok(approval)
    }

    /// 岗位和负责人都必须存在；只给了负责人时，岗位取他的岗位。
    fn check_assignment(
        &self,
        role: Option<RoleId>,
        assignee: Option<AgentId>,
    ) -> Result<(Option<RoleId>, Option<AgentId>), RuntimeError> {
        let dir = self.directory();
        if let Some(r) = &role
            && !dir.roles.contains_key(r)
        {
            return Err(RuntimeError::Invalid(format!("岗位 {r} 不存在")));
        }
        let Some(a) = assignee else { return Ok((role, None)) };
        let agent = dir
            .agents
            .get(&a)
            .ok_or_else(|| RuntimeError::Invalid(format!("员工 {a} 不存在")))?;
        if let Some(r) = &role
            && *r != agent.role
        {
            return Err(RuntimeError::Invalid(format!("员工 {a} 不属于岗位 {r}")));
        }
        Ok((Some(agent.role.clone()), Some(a)))
    }

    /// 组长麾下的小兵（D-50）：只有他的组长和人能给他派活；小兵自己不能派活给员工，只有两层。
    fn check_sub_agent(&self, by: &Author, assignee: Option<&AgentId>) -> Result<(), RuntimeError> {
        let Author::Agent { agent_id: by } = by else {
            return Ok(());
        };
        let Some(assignee) = assignee else { return Ok(()) };
        let dir = self.directory();
        if dir.agents.get(by).is_some_and(Agent::is_sub_agent) {
            return Err(RuntimeError::Invalid(
                "你是组长麾下的小兵，不能把任务派给员工；需要别人帮忙时把任务设为 blocked，在 result 里写明缺什么"
                    .into(),
            ));
        }
        if let Some(lead) = dir.agents.get(assignee).and_then(|a| a.lead.as_ref())
            && lead != by
        {
            return Err(RuntimeError::Invalid(format!(
                "{assignee} 是 {lead} 麾下的小兵，只有他的组长和人能给他派活"
            )));
        }
        Ok(())
    }

    /// 读改写一个任务：读最新的一版交给 `change`，按读到的版本条件写入；被别人抢先改了就重读、重来，
    /// `change` 会再看到最新的任务，所以权限、负责人、状态的检查都按最新的算。
    /// `change` 返回 `Ok(None)` 表示不用改；任务不存在时返回 `Ok(None)`。
    async fn modify_task<T>(
        &self,
        id: &TaskId,
        mut change: impl FnMut(Task) -> Result<Option<(Task, T)>, RuntimeError>,
    ) -> Result<Option<(Task, T)>, RuntimeError> {
        for _ in 0..TASK_WRITE_ATTEMPTS {
            let Some((current, version)) = self.store.task_versioned(id).await? else {
                return Ok(None);
            };
            let Some((task, extra)) = change(current)? else {
                return Ok(None);
            };
            let task = Self::blocked_clock(task);
            if self.store.put_task_if(task.clone(), version).await?.is_some() {
                self.after_save(&task);
                return Ok(Some((task, extra)));
            }
        }
        Err(RuntimeError::Invalid(format!(
            "任务 {id} 正被同时修改，{TASK_WRITE_ATTEMPTS} 次都没写进去，请稍后再试"
        )))
    }

    /// 受阻计时（D-48）：刚变成受阻时记下时刻，一直受阻不变，解除时清掉。
    fn blocked_clock(mut task: Task) -> Task {
        if task.status == TaskStatus::Blocked {
            task.blocked_since_ms.get_or_insert(task.updated_at_ms);
        } else {
            task.blocked_since_ms = None;
        }
        task
    }

    /// 新建任务时用：id 是新生成的，没有别人在改。改已有的任务走 [`Self::modify_task`]。
    async fn save_task(&self, task: Task) -> Result<Task, RuntimeError> {
        let task = Self::blocked_clock(task);
        self.store.put_task(task.clone()).await?;
        self.after_save(&task);
        Ok(task)
    }

    fn after_save(&self, task: &Task) {
        self.emit(RuntimeEvent::TaskChanged { task: task.clone() });
        // 有任务做完：进度估算的历史基线马上重算，不等缓存过期（F-27 ④）。借来的基线也按岗位分组缓存，一起清掉。
        if task.status == TaskStatus::Done {
            self.baselines.lock().unwrap_or_else(|p| p.into_inner()).clear();
        }
        // 临时小兵的任务结项了：等他这一轮做完收起（D-59）。
        if task.status.is_closed()
            && let Some(assignee) = &task.assignee
        {
            self.retire_when_idle(assignee);
        }
    }
}

/// 同一个任务读改写时，被别人抢先写了最多重来几次。
const TASK_WRITE_ATTEMPTS: usize = 8;

/// 已经有结论的状态：完成、受阻、取消。受阻也要回报，派活人才能决定怎么办。
fn finished(s: TaskStatus) -> bool {
    matches!(s, TaskStatus::Done | TaskStatus::Blocked | TaskStatus::Cancelled)
}

/// 重要度取整到 10%，写进提示词用。
fn importance_tenth(v: f64) -> u32 {
    ((v.clamp(0.0, 1.0) * 10.0).round() * 10.0) as u32
}
