# Flutter 桌面宽屏外壳新功能与后端适配清单

> 范围：宽屏桌面外壳重构与持续迭代（全部前端改动位于 `apps/flutter/`，不涉及 `rust/` 与 `apps/desktop/`）。
> 目的：基于最新 `main`（已含 PR #74–#80）与 Rust 后端源码逐项核对，明确哪些适配已经落地、哪些仍是当前真实存在的协议/运行时/存储缺口，便于后端按批次精准排期。
>
> **进展（2026-11-28 校准，基于 `origin/main` @ PR #80）**：
> - **已落地并接入 App**：
>   - **D-40（PR #75）**：第 **5 项**（`ThreadSummary.last_agent_id`）、第 **9 项**（`Role.coordinator`）、第 **1 项**（`list_orbit_pins` / `set_orbit_pins` + `orbit_pins_changed`）。
>   - **D-41（PR #76）**：第 **2 项**（`TaskStatus::PendingApproval`、`ApprovalSubject::TaskCompletion`、choice 0 通过 / 1 打回修改、打回附言 `resolve_approval.note`）。
>   - **D-42（PR #77）**：第 **3 项**（`create_role` / `create_agent` / `update_agent` / `delete_agent`、`celestial_style`、`org_changed`，存数据库并在启动时合并到 `ip.yaml`；注：在线建员工限制用默认工作目录，不开放自定义 `workspace`）。
>   - **D-44（PR #79）**：第 **7 项**（`update_role` / `delete_role`，App 三栏右栏「高级」页和岗位页已支持管理权限在线改岗位和员工）。
>   - **D-46（PR #81）**：第 **8 项**（`save_schedule` / `set_schedule_enabled` / `delete_schedule`，管理权限，存数据库、不写回 `ip.yaml`；定时任务表运行中可替换，调度循环常驻、换表时马上重算；App 定时任务页和员工面板能新建、编辑、启停、删除）。
>   - **F-24 ①②（PR #78 & #80，D-43）**：主机端新增 `0003_turns.sql` 与 `ip-runtime/src/progress.rs`，提供 `list_progress -> ProgressBoard`（基于历史轮次与任务统计推算进度、ETA 与 14 种“要人看”的时间点），App 已接上 `list_progress`。
> - **本轮桌面端新增功能 & 源码核出的剩余缺口**：新增第 **11–16 项**（执行小兵体系、顶部连续玻璃进度条与「小组进程」下拉卷帘对进度/日程的补全、轮次主动中止与级联全停、按员工/小兵粒度记账与只读模型槽查询、PG `0004` 迁移、权限矩阵审计），并同步细化了尚未落地的第 **4、6、8、10 项**。排期跟踪见 `docs/ip/backlog.md`（F-23、F-24）。
>
> **联调共通提示**：凡修改 `rust/crates/ip-core`、`rust/crates/ip-runtime` 或 `rust/crates/ip-server/src/protocol.rs` 中的结构体或枚举，请同步导出 TS 类型并重新生成 `apps/flutter/lib/src/protocol/wire.dart`；所有新增字段保持 `#[serde(default, skip_serializing_if = "Option::is_none")]` 确保向后兼容（特别注意 `org.rs` / `config.rs` 现有 `#[serde(deny_unknown_fields)]`）。

---

## 一、总览速查表

| 编号 | 状态 | 类别 | 功能 / 问题点 | 当前前端 / 主机现状 | 建议后端落点 |
|---|---|---|---|---|---|
| **1** | ✅ 已做（D-40） | 第一批适配 | 三条固定轨道手动拖拽落位 & 满环级联挤出同步 | 主机已提供 `list_orbit_pins` / `set_orbit_pins` / `orbit_pins_changed`，App 已接入 | — |
| **2** | ✅ 已做（D-41） | 第二批适配 | 任务「完成 · 待审批」离轨停泊 & 双向审批回流 | 主机已提供 `pending_approval`、`task_completion`、打回 `note`，App 已接入 | — |
| **3** | ✅ 已做（D-42） | 第二批适配 | `+ 新建 Bot` 动态增删岗位/员工 & 星球形态持久化 | 主机已提供 `create_role` / `create_agent` / `update_agent` / `delete_agent` / `celestial_style` / `org_changed`，App 已接入 | — |
| **4** | 🟡 第三步已做（D-47、D-55、D-62） | 显式预留 | 星球滚轮/左栏调重要度 → AI 优先级并发/预算调度 & 冲突反馈 | 重要度存在主机上、各端同步；模型端点满了按重要度排队；岗位预算紧张时按重要度保留升级模型；岗位预算用满推 `role_budget_cap`；限流（429）推 `rate_limited`，退回默认模型推 `budget_downgrade`；共享预算、共享工具争用的反馈没做 | — |
| **5** | ✅ 已做（D-40） | 协议缺口 | 对话归属员工字段（`ThreadSummary.last_agent_id`） | 主机与 App 均已接通（迁移 `0002_thread_agent.sql`） | — |
| **6** | 🟡 第一步和第二步已做（D-51、D-56、D-58、D-61） | 协议缺口 | 聊天输入框 `+` 附件上传与多模态消息透传 | 能选文件、经 `/ws` 上传、随消息发；文字附件、PDF 和 Word 转出来的文字、（能看图的端点）图片交给模型；附件放进员工工作目录，工具和外部引擎能打开；控制台能看、能下载附件；管理设备能删附件（D-61）；Slack 收发文件还没做 | — |
| **7** | ✅ 已做（D-44） | 协议缺口 | 三栏右栏「高级」页与岗位页在线编辑 | 主机已提供 `update_role` / `delete_role`，App 已支持管理权限在线编辑 | — |
| **8** | ✅ 已做（D-46） | 协议缺口 | 定时任务热加载 & 客户端在线增删改启停 | 主机已提供 `save_schedule` / `set_schedule_enabled` / `delete_schedule`，换表时调度循环马上重算，App 已接入 | — |
| **9** | ✅ 已做（D-40） | 协议缺口 | 中心「太阳（幕僚长）」显式标识（`Role.coordinator`） | 主机与 App 均已接通，旧主机仍自动回退名称猜测 | — |
| **10** | ✅ 已做（D-49、D-52、D-57） | 体验优化 | 补齐剩余实时推送事件（消除前端防抖轮询） | 费用、报告、定时任务、叫停、暂停都推了，App 不再在一轮结束后重拉；小兵不另加事件：生成、收起走 `org_changed`，进度走 `list_progress` | — |
| **11** | ✅ 已做（D-50、D-54、D-57、D-59） | 本轮新功能 | 组长行星麾下「执行小兵（石雕卫星 Bot）」编配、隔离插话与步骤流 | 组织字段和隔离、对话列表分来源和插话、暂停和级联全停、组长自己派临时小兵（做完收起）都做了，App 已接入；真模型小评测跑过（`docs/ip/evals/2026-11-29-sub-agent-split/`；组长派完就结束这一轮，`docs/ip/evals/2026-11-30-sub-agent-turn-end/`） | — |
| **12** | ✅ 已做（D-48、D-60） | 本轮新功能 | 顶部连续玻璃进度条 & 等宽「小组进程」下拉卷帘（`SquadProgressPanel`）与日程/进度补全 | 主机给了日程的用时中位数和今天的运行、任务受阻时刻、改标题和截止时间，进度表标出定时任务开的对话，App 都接上了；岗位能写 `squad_name`，小兵的进度用进度表里小兵那一行、挂在组长名下 | `ip-server/src/ws.rs` & `schedule.rs`、`ip-core/src/work.rs`、`ip-runtime/src/progress.rs` & `work_tools.rs` |
| **13** | ✅ 已做（D-49、D-57） | 🆕 源码扫出 | 运行中轮次主动中止 / 暂停 & 组长级联全停 | 叫停（`stop_agent`）、暂停和恢复（`pause_agent`、`resume_agent`）、带 `cascade` 时连带麾下小兵；App 小兵面板的暂停和全停接到主机 | — |
| **14** | ✅ 已做（D-53） | 🆕 源码扫出 | 按员工/小兵粒度记账（Token/费用）+ 只读模型槽列表 & 能力摘要 | `SpendToday.by_agent` 每一轮按员工记一份；`list_model_slots` 列端点和模型，不带地址和密钥；`Agent` 带只读的工具、引擎、MCP 服务器；App 已接入 | — |
| **15** | ✅ 已做（迁移 0006） | 🆕 源码扫出 | PostgreSQL 迁移与高频查询索引补全 | 任务表按执行对话、派活对话查走表达式索引，`ip bench store` 盯着；定时任务运行记录、重要度、小兵字段已在 D-48、D-47、D-50 里存了；对话的 `kind`、`title` 随第 11 项 | — |
| **16** | ✅ 已做（D-48 起各项） | 🆕 源码扫出 | 权限矩阵收口（`daily_allows`）与安全边界审计 | `ListSchedules` 已放行；后来新加的请求各自定了日常还是管理（叫停、暂停、恢复、重要度给日常，改组织、改定时任务、模型槽给管理）；在线建的员工和小兵只用默认工作目录 | — |

---

## 二、待开发核心增进项详解（按优先级与模块）

### 模块 A：顶部进度条 & 「小组进程」下拉卷帘（对应 `TopTaskProgressHud` + `SquadProgressPanel`）

#### 12. 小组进程卷帘与日程 / 进度引擎补全（`TODO(backend-task-progress)`，**P0**）

> **第 1–3 条已做（`docs/ip/m2-spec.md` D-48）**：`daily_allows()` 放行 `ListSchedules`；`LastRun.duration_ms`、`running`，`ScheduleView.avg_duration_ms`（实际是中位数）、`today_runs`；`Task.blocked_since_ms`；`UpdateTask` 加 `title`、`due_ms`、`clear_due`。和建议不同：定时触发不自动建 `Task(schedule_id)`，而是在 `list_progress` 的 `Estimate` 上标 `schedule_id`（理由见 D-48）。自报步骤已由 D-45 的 `update_plan` 做了。第 4 条见 D-60：岗位加可选的 `squad_name` 当小组名；小兵的进度不加新接口，用 `list_progress` 里小兵那一行，App 挂到组长名下。App 接上了（2026-11-29）：卷帘的“均耗”用 `avg_duration_ms`（没有时不写，不再写死 6 分钟），今天的状态和用时看 `today_runs`，“卡住 Nm”按 `blocked_since_ms` 换成本机时钟算，带 `schedule_id` 的对话画成例行；任务卡片的“编辑”能改标题和截止时间。

- **产品行为**：
  - 顶部常驻 Apple Liquid Glass 连续进度条（紧挨左上角「待办」右侧，真实微缩 `CelestialBody` / `StoneCharm` 沿 `0%..100%` 轨道推进，右端客观英文状态 `6 running` / `5 active · 1 blocked` / `next 23:00` / `all clear`）。
  - 点击或下拉后，进度条原地替换为**严格等宽**的「小组进程」下拉卷帘（Swiss 四纵轴对齐、方案 A 单层无闪烁悬停），自上而下呈现：活跃小组（组长行星进度弧 + 主任务航迹 + 嵌套伴飞小兵 + 右墙纯剩余时间 / `38m blocked`）→ `接下来 · 今日日程`（左侧时刻 + 裸浮行星 + 右墙历史均耗 `~10 min`）→ 底部 `待命 N` 裸浮行星行。
  - 前端已对接 `origin/main` 的 `list_progress -> ProgressBoard`（F-24 ①），但在与 Rust 源码逐行对照后，仍有 **4 个真实缺口**需要补齐：
- **需后端增进**：
  1. **修复 `daily_allows()` 漏放只读 `ListSchedules`**（`rust/crates/ip-server/src/ws.rs` L88–L127）：
     - 当前 `origin/main` 上 `ListSchedules` 未列入 `daily_allows()`，日常权限设备展开「小组进程」卷帘时拉不到「接下来 · 今日日程」。建议将只读 `Request::ListSchedules` 放行给 `Scope::Daily`（`RunSchedule` / 写操作仍保留给 `Scope::Admin`）。
  2. **定时例行（`Schedule`）均耗统计与 `Task` 联动**（`rust/crates/ip-server/src/schedule.rs`）：
     - `LastRun` 增加 `duration_ms: Option<i64>`（对应轮次 `TurnFinished` 时回填）；
     - `ScheduleView` 增加 `avg_duration_ms: Option<i64>`（按近期成功运行计算中位数/均值，替换前端硬编码的 `avgMinutes: 6`）与 `today_runs: Vec<LastRun>`（准确区分今日已完成 / 运行中 / 失败 / 待触发）；
     - 定时触发（`schedule::send`）支持自动创建带 `schedule_id: Option<String>` 的 `Task`（标记为例行类型），让运行中的定时任务天然以金色例行航迹同步进入 `list_progress`、顶部进度条和小组卷帘。
  3. **`Task` 精确受阻计时 & 在线编辑 & 自报步骤（衔接 `progress-design.md` 第 5 节）**：
     - `Task` 新增 `blocked_since_ms: Option<i64>`（进入 `Blocked` 时写入、解除阻塞时清空；目前前端只能用 `updated_at_ms` 近似，任务被编辑即重置 `38m blocked`）；
     - `Request::UpdateTask` 与 `TaskUpdate` 扩展支持在线修改 `title`、`due_ms`；
     - 后续 F-24 第二步落地时，在 `Task` 与员工工具 `work_tools::update_task` 增加可选自报字段 `step_index: Option<u32>`、`step_total: Option<u32>`、`step_summary: Option<String>`，并在 `ProgressBoard` 优先采用语义步骤短语。
  4. **小组正式名称与小兵进度聚合**：
     - `Role` 可选增加 `squad_name: Option<String>`（缺省由前端退回 `role.displayName`）；
     - `ProgressBoard` 配合第 11 项返回小兵粒度的运行项，供卷帘在组长行下直接渲染真实小兵进度。
- **前端代码位置**：
  - `apps/flutter/lib/src/ui/shell/task_progress.dart`（`TaskProgressSnapshot.collect`、`TaskProgressSyncPort`）
  - `apps/flutter/lib/src/ui/shell/task_progress_hud.dart`（`TopTaskProgressHud`、`SquadProgressPanel`）
  - `apps/flutter/lib/src/app_state.dart`（`schedules` 拉取、`taskProgressSnapshot`）

---

#### 8. 定时任务热加载与客户端在线增删改启停（**P1**，与第 12 项协同）

> **已做（PR #81，`docs/ip/m2-spec.md` D-46）**：下面三条都照做了，和建议不同的两处：启停叫 `set_schedule_enabled`（不叫 `ToggleSchedule`）；不推 `ScheduleChanged` 事件，三个请求都回复改完后的整张 `ScheduleView[]`。和第 12 项相关的日程均耗、`daily_allows` 放行 `ListSchedules` 不在这一项里，没做。

- **Rust 源码核实缺口**：
  - `rust/crates/ip-server/src/schedule.rs` 中 `Schedules.items: Vec<(ScheduleSpec, Cron, i64)>` 无锁且不可变；
  - `schedule::spawn`（L258–L261）在启动时若 `app.schedules.is_empty()` 直接 `return`，导致运行期动态新增的第一条定时任务根本没有后台调度协程去触发；
  - `protocol.rs` 仅开放 `ListSchedules` 和 `RunSchedule`，客户端无法新建、编辑 cron、启停或删除。
- **需后端增进**：
  1. 将 `Schedules.items` 升级为 `RwLock` 托管，持久化到 PostgreSQL（沿用 `rules::load_saved` / `org_admin` 的「数据库保存优先覆盖 `ip.yaml`」模式）；
  2. `schedule::spawn` 改为常驻后台协程 + `tokio::sync::Notify`，列表更新时立即唤醒重算最近触发时刻；
  3. 开放管理权限 RPC：`SaveSchedule`、`ToggleSchedule { schedule_id, enabled }`、`DeleteSchedule { schedule_id }`，并广播 `RuntimeEvent::ScheduleChanged`。
- **前端代码位置**：`apps/flutter/lib/src/ui/admin/schedules_page.dart`、`apps/flutter/lib/src/ui/shell/agent_panel.dart`、`apps/flutter/lib/src/ui/shell/task_progress.dart`（`TaskProgressSyncPort.syncRoutineSaved`）。

---

### 模块 B：宇宙三层架构 — 执行小兵体系 & 轮次中止控制

#### 11. 组长行星麾下「执行小兵（石雕卫星 Bot）」编配、隔离执行流与人工插话纠偏（`TODO(backend-subagents)`，**P1**）

> **主机方案见 [sub-agents-design.md](sub-agents-design.md)**（2026-11-28）：小兵就是同岗位的普通员工，多一个 `lead`；插话走现有的 `send`，状态走 `list_progress`，生成、收起走 `org_changed`，不另加五种小兵事件。维护者 2026-11-28 定了方案第 7 节的问题（小兵能换模型、保持两层），按第 5 节分四步做。第一步（组织字段和隔离）见 m2-spec D-50，第二步（对话列表、插话）见 D-54。

- **产品行为**：
  - 宇宙层级扩展为三层：**太阳（幕僚长） → 行星（组长级 Bot） → 石雕小卫星（执行小兵 Bot）**。
  - 支持常驻编制（`persistent`）与任务临时分身（`ephemeral`）混合态；4 种石雕形态（`crescent` / `starlet` / `comet` / `cloud`）× 2 套材质配色（`stone` 白石 / `gold` 鎏金）。
  - 天穹上平时在组长行星外侧极细倾斜副轨道静默绕行，悬停组长或小兵时平滑舒展显名；点击石雕卫星或组长左栏「麾下小兵」任意行，在同一个三栏 Liquid Glass 大窗内**原位下钻**到 `SubAgentPanel`（隔离步骤摘要 + 独立人工插话纠偏框 + 右栏三页 Inspector）。
- **需后端增进（可复用 `rust/crates/ip-runtime/src/work.rs` 现有 `max_delegation_depth = 3`、`Task.depth` 与同源批量回醒机制）**：
  1. **扩展 `Agent` / `AgentConfig` 从属与形态字段**（`rust/crates/ip-core/src/org.rs` & `ip-server/src/config.rs` & `org_admin.rs`）：
     - `parent_agent_id: Option<AgentId>`（空 = 顶层太阳或组长；非空 = 某组长麾下执行小兵）
     - `agent_tier: Option<"lead" | "worker">`（默认 `lead`）
     - `lifecycle: Option<"persistent" | "ephemeral">`
     - `specialty: Option<String>`（小兵专项职责与隔离系统提示词）
     - `charm_style: Option<"crescent" | "starlet" | "comet" | "cloud">`
     - `charm_tone: Option<"stone" | "gold">`
     - `model_override: Option<String>`（可选覆盖组长默认轻量模型）
     - `inherit_parent_budget: bool`（默认 `true`，计费与限额归属所属组长岗位）
  2. **路由与对话隔离**：
     - `Router` 与 `Shared::roster()` 默认不对用户顶层闲聊路由到 `worker` 小兵；小兵优先供所属组长通过新增工具 `spawn_sub_agent` 派生或指派；
     - `ThreadSummary`（`ip-store`）增加 `kind: "direct" | "task" | "schedule" | "sub_agent"`，且 `ListThreads` 增加可选过滤 `include_sub_agents?: bool`（默认 `false`），防止小兵内部会话污染顶层历史列表。
  3. **小兵管理与隔离插话 WS RPC**（接入前端 `SubAgentSyncPort`）：
     - `SpawnSubAgent`：`{ parent_agent_id, id?, name, specialty, lifecycle, charm_style, charm_tone, model_override?, tools?, inherit_parent_budget? } -> SubAgent`
     - `UpdateSubAgent`：`{ sub_agent_id, name?, specialty?, charm_style?, charm_tone?, lifecycle?, model_override?, tools? } -> SubAgent`
     - `SteerSubAgent`：`{ sub_agent_id, text } -> Message`（写入小兵隔离会话并立即唤醒，**绝不写入组长主对话**）
     - `DeleteSubAgent`：`{ sub_agent_id } -> null`
  4. **实时广播事件与进度接入**：
     - `RuntimeEvent` 新增 `SubAgentSpawned`、`SubAgentUpdated`、`SubAgentStatusChanged`、`SubAgentStepRecorded`、`SubAgentRetired`；
     - `list_progress`（`ip-runtime/src/progress.rs`）同步纳入活跃小兵项，供顶部进度条和小组卷帘直接渲染。
- **前端代码位置**：
  - `apps/flutter/lib/src/ui/shell/sub_agent.dart`（模型、`toPlannedWireJson()`、`SubAgentSyncPort`）
  - `apps/flutter/lib/src/ui/shell/stone_charm.dart`（4 种 3D 浮雕石雕绘制器）
  - `apps/flutter/lib/src/ui/shell/sub_agent_panel.dart`（组长左栏「麾下小兵」与原位下钻三栏窗）
  - `apps/flutter/lib/src/ui/shell/desktop_shell.dart`（副轨道绕行与悬停舒展）
  - `apps/flutter/lib/src/app_state.dart`（本地闭环与 `subAgentSyncPort`）

---

#### 13. 运行中轮次主动中止 / 暂停与组长级联全停（**P1**，🆕 源码扫出）

> **员工级的叫停已做（`docs/ip/m2-spec.md` D-49）**：`stop_agent { agent_id }`（日常权限）回 `StopOutcome`，停下正在做的一轮（模型流断开、外部引擎整组进程终止）、清掉排着的，推 `turn_cancelled { agent_id, thread_id, by, dropped }`。和建议不同：用 `tokio::sync::watch` 传叫停请求，没有引入 `tokio-util` 的 `CancellationToken`。`stop_sub_agent`、`pause_sub_agent`、`resume_sub_agent` 和 `cascade_sub_agents` 随第 11 项做。
>
> **暂停和级联也做了（D-57）**：和建议不同，不单开小兵的请求，对所有员工都能用：`pause_agent`、`resume_agent`、`list_paused_agents`（日常权限），`stop_agent`、`pause_agent`、`resume_agent` 带 `cascade: true` 时连带麾下小兵；暂停用 `watch` 通道传，不是 `AtomicBool`，暂停时排着的不清，恢复后被打断的那一轮重做。推 `agent_pause_changed`，`turn_cancelled` 加 `paused`。

- **Rust 源码核实缺口**：
  - `rust/crates/ip-runtime/src/agent.rs` 中 `Worker::run` / `Worker::turn` 目前没有任何 `CancellationToken`；
  - 虽然 `ip-models/src/openai.rs`（L96–L99）在 receiver drop 时能取消 HTTP 流，但 `Runtime` 无法主动中断正在执行的工具调用、外部引擎子进程（Codex / Claude Code）或清空 `inbox` 中排队待处理的 `Work`；
  - 前端小兵面板的「单兵暂停 / 恢复」与组长「全停麾下小兵」目前只能改本地状态。
- **需后端增进**：
  1. 在 `AgentEntry` 增加 per-turn `CancellationToken` 与 `paused: AtomicBool`；
  2. 新增 RPC：`StopAgent { agent_id, cascade_sub_agents?: bool }`、`StopSubAgent { sub_agent_id }`、`PauseSubAgent { sub_agent_id }`、`ResumeSubAgent { sub_agent_id }`；
  3. 触发中止时立即 drop 模型流 / 终止外部引擎子进程、排空未开始队列，并广播 `RuntimeEvent::TurnCancelled { agent_id, thread_id }`；
  4. 保障容错隔离：单兵中止/暂停/失败不拖垮同组其他小兵；组长 `cascade_sub_agents: true` 时服务端级联中止其麾下全部活跃小兵。

---

### 模块 C：高阶调度、可观测性、多模态与实时事件

#### 4. 星球重要度持久化 → AI 并发/预算调度传导 & 资源冲突反馈（**P2**）

> **第一步已做（`docs/ip/m2-spec.md` D-47）**：
> - 1：照做了，但没加在 `Agent` 上，另开一张表（和第 1 项的轨道表一样）：`list_agent_importance`、`set_agent_importance`、`clear_agent_importance`，事件 `agent_importance_changed`。
> - 2：并发闸门在 `ip-runtime`（`gate.rs`）里，按“协调员 → 等了 2 分钟的 → 重要度 → 先来后到”放行，没按轨道排（轨道是紧急度，主机只知道人固定了的那些）；顺位注入的是协调员的同事名单，写的是重要度，不是 App 算的 `#N`。
> - 3：照做了，`ResourceContention` 多了 `endpoint`、`capacity`，`kind` 现在只有 `concurrency_cap`，`disposition` 只有 `prioritized`、`queued`；另有 `list_resource_contention` 连上时拉。
> - 没做：预算紧张时高顺位保留 `model.escalate`、低顺位回退 `model.default`，429 限流的反馈。会改花费和质量，等维护者定。
>
> **第二步已做（`docs/ip/m2-spec.md` D-55，维护者 2026-11-29 定）**：
> - 预算紧张的线是岗位今天用到每日预算的 80%；没有全队共享预算，只看岗位的。
> - 紧张时要升级的那一轮，只有协调员和重要度 ≥ 70% 的员工保留升级模型，其余退回默认模型；按重要度的绝对值分，不按顺位分。
> - 冲突反馈只加了岗位预算用满（`role_budget_cap`，员工 `paused`）；限流（429）、共享预算、共享工具争用和退回默认模型（`downgraded`）的反馈没做。
>
> **第三步已做（`docs/ip/m2-spec.md` D-62，维护者 2026-11-29 定）**：模型端点回 429、员工等着重试时推 `rate_limited`（`retrying`），预算紧张这一轮退回默认模型时推 `budget_downgrade`（`downgraded`），结束就清掉；共享预算、共享工具争用不做。

- **Rust 源码核实缺口**：
  - `rust/crates/ip-models/src/openai.rs`（L62）当前使用普通 FIFO `tokio::sync::Semaphore` 控制 `max_concurrency`，高重要度星球无法在并发打满或 429 限流时插队放行；
  - `rust/crates/ip-runtime/src/budget.rs` 仅有单岗位硬上限截断（超限即报错），尚无团队预算紧张时按权重倾斜/降级策略；
  - `rust/crates/ip-runtime/src/prompt.rs` 未向中心太阳（幕僚长）注入全队重要度顺位。
- **需后端增进**：
  1. **持久化与 RPC**：`Agent` 新增 `importance: Option<f64>`（`0.0..1.0`，`null` 回自动）与 `importance_updated_at: Option<i64>`；开放 `SetAgentImportance { agent_id, importance, updated_at_ms }` 与 `ClearAgentImportance { agent_id }`（接入前端 `ImportanceSyncPort`，滚轮已自带 300ms 防抖）。
  2. **优先级并发与预算传导**：将端点并发闸门升级为**优先级信号量/优先级等待队列**（按「有效重要度 → 轨道 → 调权时间」排队放行）；预算紧张时高顺位保留 `model.escalate`，低顺位回退 `model.default`；将全队顺位注入幕僚长系统提示词影响派单先后。
  3. **冲突事件**：争用发生时推送 `RuntimeEvent::ResourceContention { kind, occurred_at_ms, summary, queue[...] }`（接入前端 `ContentionFeedbackPort`）。
- **前端代码位置**：`apps/flutter/lib/src/ui/shell/planet_importance.dart`、`apps/flutter/lib/src/app_state.dart`、`apps/flutter/lib/src/ui/shell/desktop_shell.dart`。

---

#### 14. 按员工 / 小兵粒度记账 & 只读模型槽/能力查询（**P2**，🆕 源码扫出）

> **已做（`docs/ip/m2-spec.md` D-53）**：和建议不同的几处：
> - `by_agent` 只算员工自己的轮次：岗位记忆的提炼、叫停的一轮停之前花的只记在岗位上，一个岗位的员工加起来可能比岗位的少。
> - `list_model_slots` 只给管理设备（表单只有管理设备用得上），回复按端点归好：端点名、能不能看图、同时几个请求，和每个模型配没配价格、哪些岗位和小兵在用。模型取配了价格的和现在用着的。
> - `Agent` 的三个字段由主机按员工实际拿到的填，配置和请求里写了也会被换掉；没有的不带。`mcp_servers` 连没连上的服务器都算。

- **Rust 源码核实缺口**：
  - `rust/crates/ip-runtime/src/budget.rs` 与 `SpendToday`（`ip-runtime/src/lib.rs` L245–L257）目前只按 `RoleId` 聚合费用与 token；同岗位多位员工或组长麾下多名小兵无法区分各自消耗（小兵右栏 Inspector 的 `tokenEstimate` 无法接真值）。
  - `ip-server` 没有只读接口列出主机在 `ip.yaml` 中已配置的端点与模型槽（新建 Bot 与在线改岗位表单目前只能手填 `<端点>/<模型>` 字符串，容易拼错被校验拒掉）。
  - `Agent` 下发给前端时不包含 `tools_enabled` / `engine_kind` / `mcp_servers` 只读能力摘要。
- **需后端增进**：
  1. `SpendToday` 新增可选 `by_agent: BTreeMap<AgentId, AgentSpend>`（含当日 `usd` 与 `Usage`）；
  2. 新增只读 RPC `ListModelSlots`（返回已配置端点名、可用模型与是否已配价格，**严禁泄露任何 API key 或环境变量值**）；
  3. `Agent` 补充非敏感只读字段 `tools_enabled: bool`、`engine_kind: Option<String>`、`mcp_servers: Vec<String>`。

---

#### 6. 聊天多模态附件上传与透传（**P2**）

> **第一步已做（`docs/ip/m2-spec.md` D-51）**：和建议不同的几处：
> - 上传和下载没开 HTTP 端点，走 `/ws` 的 `upload_attachment`、`read_attachment`（内容 base64，单个最大 8 MiB），鉴权和权限检查和别的请求一样；
> - 内容存在数据库的 `attachments` 表里（迁移 0005），不存 `<data_dir>/attachments/`；
> - 附件引用加在 `Body::Text.attachments` 上，`send` 加 `attachments`；`SteerSubAgent` 还没有，等第 11 项；
> - 交给模型：文字附件写进消息，图片只交给 ip.yaml 写了 `images: true` 的端点，别的文件只写一句说明。
>
> **第二步的转文字已做（`docs/ip/m2-spec.md` D-56）**：PDF 和 Word（docx）上传时转成文字，存进附件表（迁移 0007），员工的每一轮当文字附件交给模型。在子进程（`ip attachment-text`）里转，限时间、限内存，解析坏文件崩了也不拖垮主机。扫描版 PDF、旧的 .doc 转不出字。附件放进员工的工作目录见 D-58：有工作目录的员工每一轮开始时把附件写进 `attachments/<附件 id>/<文件名>`，工具和外部引擎都能打开，不跟着符号链接写到外面。

- **现状缺口**：`apps/flutter/lib/src/ui/chat_page.dart`（L559–L566）左下角 `+` 按钮置灰占位；`rust/crates/ip-core/src/message.rs` 的 `Body` 仅含 `Text / ToolCall / ToolResult / Summary`。
- **需后端增进**：新增受鉴权 HTTP 上传/下载端点（`POST /attachments`、`GET /attachments/:id`，校验 MIME 与体积并存 `<data_dir>/attachments/`）；`Request::Send`（及 `SteerSubAgent`）与 `Body` 增加附件引用并在 `ip-models` 转为多模态内容透传。

---

#### 10. 补齐剩余实时推送事件（**P2**）

> **已做（`docs/ip/m2-spec.md` D-52；叫停在 D-49）**：`spend_changed`（带整张表，一轮结束前推）、`reports_changed`（员工的报告变了才推，带他的全部报告）、`schedules_changed`（不带内容，各端重拉）。和建议不同：`ScheduleChanged` 叫 `schedules_changed`、不带内容。小兵不另加事件（方案见 `sub-agents-design.md` 第 2 节，2026-11-29 核对）：生成、收起（含 D-59 的临时小兵）和在线改组织走同一条路，推 `org_changed`；暂停推 `agent_pause_changed`（D-57），叫停推 `turn_cancelled`（D-49），进度走 `list_progress`。

- **现状**：`OrgChanged`（D-42）与 `OrbitPinsChanged`（D-40）已补齐；但报告新增、费用变动、定时任务变更、轮次取消仍缺少事件，前端靠防抖定时器重拉。
- **需后端增进**：`RuntimeEvent` 按需补齐 `ReportChanged`、`SpendChanged`、`ScheduleChanged`、`TurnCancelled` 及第 11 项小兵事件，并纳入 `EventLog` 序号体系以支持断线 `since` 补发。

---

### 模块 D：存储迁移与权限安全基础设施

#### 15. PostgreSQL `0004` 迁移与索引补全（**P1**，🆕 源码扫出）

> **已做（迁移 0006）**：和建议不同的几处：
> - 迁移编号是 0006，0004、0005 已经给了员工自报的计划和附件。
> - `tasks` 只建两条索引：`(json->>'thread_id')` 和 `(json->>'origin_thread_id', id)`，正好是 `task_by_thread`、`tasks_from_thread` 的查法。主机没有按 `assignee` 查任务的地方，`Task` 也没有 `schedule_id`（定时任务开的对话由 D-48 按运行记录标出），所以这两条不建。开发机上 2 万个任务时，一次查找 p50 从约 2.6 毫秒降到 0.16 毫秒；`ip bench store` 加了这一项，p95 目标 3 毫秒。
> - `schedule_runs` 没另建表：D-48 已经把每条定时任务最近 20 次运行存在设置表里，用时按 `turns` 表现算，用时中位数 `avg_duration_ms` 和今天的运行都有了。
> - 小兵字段和重要度已经存了：小兵字段随在线改组织存在设置表的 `org.console` 里（D-50），重要度存在 `star_map.importance` 里（D-47），不用另建表。
> - `threads` 的 `kind`、`title` 没加：主机现在没有对话种类和标题，加了列也没人写，随第 11 项小兵的对话列表一起做。

- **Rust 源码核实缺口**：当前已有 `0001_init.sql`、`0002_thread_agent.sql`、`0003_turns.sql`；但 `ip-store/src/lib.rs`（L371–L387）中 `task_by_thread` / `tasks_from_thread` 仍全表扫描 `tasks.json`，且尚未建 `schedule_runs`、小兵/重要度扩展表。
- **需后端增进（`rust/crates/ip-store/migrations/0004_*.sql`）**：
  1. `threads` 表增加 `kind TEXT NOT NULL DEFAULT 'direct'`、`title TEXT` 及复合索引 `(last_agent_id, kind, last_at_ms DESC)`；
  2. `tasks` 表增加表达式索引：`(json->>'thread_id')`、`(json->>'origin_thread_id')`、`(json->>'assignee')`、`(json->>'schedule_id')`；
  3. 新增 `schedule_runs` 表（记录每次触发时间、状态、`duration_ms`、`thread_id`，供计算真实 `avg_duration_ms` 与当日记录）；
  4. 扩展组织持久化存储以承载小兵字段与 `Agent.importance` / `importance_updated_at`。

---

#### 16. 权限矩阵收口（`daily_allows`）与安全边界（**P0**，🆕 源码扫出）

> **`ListSchedules` 已放行给日常（D-48）**。后来新加的请求各自定了日常还是管理（2026-11-29 核对 `ws.rs::daily_allows()`）：
> - 日常：叫停 `stop_agent`（D-49）、暂停和恢复 `pause_agent`、`resume_agent`、`list_paused_agents`（D-57，带 `cascade` 时连带小兵），插话走 `send`（D-54），重要度 `set_agent_importance`、`clear_agent_importance`（D-47）。
> - 管理：改组织 `create_role`、`update_role`、`delete_role`、`create_agent`、`update_agent`、`delete_agent`（D-42、D-44，建小兵也走这几个），改定时任务 `save_schedule`、`set_schedule_enabled`、`delete_schedule` 和 `run_schedule`（D-46），`list_model_slots`（D-53，只有管理设备的表单用得上）。
> - 重要度和建议不同，留在日常（维护者 2026-11-29 定）：D-55 以后它会影响预算紧张时谁保留升级模型，但花费总量仍被岗位每日预算封顶。
> - 路径：在线建的员工和组长派的临时小兵（D-59）都只用默认工作目录，客户端传不了宿主机路径（D-42）。

- **权限划分建议（`rust/crates/ip-server/src/ws.rs`）**：
  - **放行 `Scope::Daily`（日常设备）**：`ListSchedules`（**当前漏放，需立即补上**）、`ListModelSlots`（只读，不含密钥）、`SteerSubAgent`、`StopAgent` / `StopSubAgent` / `PauseSubAgent` / `ResumeSubAgent`（若希望日常设备可随时喊停/纠偏；否则按安全策略归入 Admin）。
  - **严限 `Scope::Admin`（管理设备）**：`SaveSchedule` / `ToggleSchedule` / `DeleteSchedule`、`SpawnSubAgent` / `UpdateSubAgent` / `DeleteSubAgent`、`SetAgentImportance` / `ClearAgentImportance`（若涉及预算倾斜）。
- **路径与配置安全**：动态新建小兵延续 D-42 原则，默认不开放客户端随意传入任意宿主机 `workspace` 路径（或在确需自定义时严格校验白名单根目录、防路径穿越）。

---

## 三、已落地项历史记录（PR #75–#80 归档参考）

| 原编号 | 规格编号 | 已落地能力摘要 |
|---|---|---|
| **1** | D-40（PR #75） | `list_orbit_pins` / `set_orbit_pins` + `orbit_pins_changed`，三轨手动固定多端同步 |
| **2** | D-41（PR #76） | `TaskStatus::PendingApproval` + `ApprovalSubject::TaskCompletion` + `resolve_approval.note` 打回说明 |
| **3** | D-42（PR #77） | `create_role` / `create_agent` / `update_agent` / `delete_agent` + `celestial_style` + `org_changed` |
| **5** | D-40（PR #75） | `ThreadSummary.last_agent_id`（迁移 `0002_thread_agent.sql`），重启不丢普通历史对话归属 |
| **7** | D-44（PR #79） | `update_role` / `delete_role`，App 三栏右栏「高级」页与岗位页支持在线编辑 |
| **9** | D-40（PR #75） | `Role.coordinator` 显式标记中心太阳（幕僚长） |
| **F-24 ①②** | D-43（PR #78 & #80） | `0003_turns.sql` + `ip-runtime/src/progress.rs` + `list_progress -> ProgressBoard` + App 进度接入 |

---

## 四、非后端本地 / 平台备忘（无需后端改动）

- **外观深浅色持久化**：`apps/flutter/lib/src/ui/shell/settings.dart`（`themeChoice`），后续仅需前端落本机存储。
- **桌面端离线推送**：`apps/flutter/lib/src/push/lock_push.dart` 目前仅移动端接入 `ip-relay`，桌面端走前台常驻连接 + 系统通知。
- **纯前端视觉与交互层**：文艺复兴天穹与天体着色器、顶部连续玻璃进度条与等宽「小组进程」下拉卷帘（Swiss 四纵轴排版 + 方案 A 零闪烁悬停）、本地演示环境变量（`IP_DEMO_PLANETS` / `IP_DEMO_APPROVALS`）均无需后端适配。

---

## 五、推荐后续后端排期顺序

1. **Batch A（P0 · 立竿见影修复与卷帘闭环）**：第 **16 + 12 项**（`daily_allows` 放行 `ListSchedules`、`LastRun.duration_ms` & `ScheduleView.avg_duration_ms`、日程触发关联 `Task(schedule_id)`、`Task.blocked_since_ms`、`UpdateTask` 支持改标题/截止时间）。
2. **Batch B（P1 · 执行小兵与实时指挥闭环）**：第 **11 项**（组长-小兵从属关系、`spawn/update/steer/delete_sub_agent`、`ThreadSummary.kind`、`list_progress` 小兵维度）、第 **13 项**（`CancellationToken` 轮次中止/暂停与组长级联全停）、第 **8 项**（定时任务热加载与在线增删改启停）、第 **15 项**（PG `0004` 迁移与索引）。
3. **Batch C（P2 · 资源调度、细粒度监控与多模态）**：第 **4 项**（重要度持久化 → 优先级并发闸门、预算软降级与 `ResourceContention`）、第 **14 项**（员工/小兵粒度记账 + 只读 `list_model_slots`）、第 **10 项**（补全剩余实时推送事件）、第 **6 项**（聊天多模态附件）。
