# M2 规格：Slack 渠道、MCP 服务端、Codex 引擎

> **这是活文档。** 接口、表结构、行为有变化时，先改这里，再改代码，两者放在同一个 PR 里。
> 当前版本：v0.61（2026-12-14）。第 3 到 6 节（D-01 到 D-25）和 D-26、D-27 都已实现；D-28（确认前持久化、处理成功后才记去重，#69）是提议，代码和这次修改在同一个 PR 里，等工程师审查。M2-6（真实 Codex 验收）2026-11-14 通过。D-20、D-23 加了会话累计用量（修 backlog E-10 的重复记账，v0.20），是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-37（Socket Mode 经 HTTP 代理连接，backlog E-12，v0.22）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-35 的 iPhone 实现（F-21 之五，v0.23）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-38（回复里提到的报告作为文件发进线程，backlog E-13，v0.24）是提议，代码和这次修改放在同一个 PR 里，等工程师审查。D-39（浏览器走 Playwright MCP、`mcp_servers` 的 `tools` 白名单，backlog E-5，v0.25）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-40（App 桌面外壳的协议补充：对话的最后回复员工、协调岗位标记、星图轨道表，backlog F-23，v0.26）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-41（任务完成待验收，backlog F-23 ②，v0.27）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-42（在线改组织，backlog F-23 ③，v0.28）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-43（员工的任务进度和“要人看”的时间点，第一步主机按历史推算，backlog F-24，v0.29）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-44（在线改岗位、删岗位，backlog F-23 ⑦，v0.30）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-45（员工自报计划，backlog F-24 ④，v0.32）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-46（在线改定时任务，backlog F-23 ⑧，v0.33）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-47（星球重要度和模型端点排队，backlog F-23 ④ 第一步，v0.34）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-48（小组进程卷帘的日程和任务补全，backlog F-23 ⑫⑯，v0.35）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-49（叫停员工手上的工作，backlog F-23 ⑬，v0.36）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-50（组长麾下的执行小兵第一步：组织字段和隔离，backlog F-23 ⑪，v0.37）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-51（聊天附件，backlog F-23 ⑥ 第一步，v0.38）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-52（补齐推送事件：费用、报告、定时任务，backlog F-23 ⑩，v0.39）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-53（按员工记账、只读的模型槽列表、员工的能力，backlog F-23 ⑭，v0.40）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-54（对话列表分来源、不被小兵淹没，小兵插话，backlog F-23 ⑪ 第二步，v0.41）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-55（按重要度倾斜预算、岗位预算用满的反馈，backlog F-23 ④ 第二步，v0.42）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-56（PDF、Word 附件转成文字，backlog F-23 ⑥ 第二步，v0.43）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-57（暂停、恢复员工，叫停组长时连带小兵，backlog F-23 ⑪ 第三步，v0.44）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-58（附件放进员工的工作目录，backlog F-23 ⑥ 第二步，v0.45）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-59（组长自己派临时小兵，backlog F-23 ⑪ 第四步，v0.46）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-60（小组名和小兵进度，backlog F-23 ⑫ 第 4 条，v0.47）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-61（删除附件，backlog F-23 ⑥ 第二步，v0.49）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-62（限流和退回默认模型的反馈，backlog F-23 ④ 第三步，v0.50）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-63（定时任务失败重试，还失败才通知，backlog D-7，v0.52）是提议，代码和这次修改在同一个 PR 里。D-64（用部署主人自己的订阅跑引擎，backlog E-17，v0.53）、D-65（Google Antigravity 引擎，经 ACP，backlog E-18，v0.54）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-66（换执行方时的交接摘要，backlog E-19，v0.55）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-67（高危操作先问人：审批卡片，backlog E-20，v0.56）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-73（外部引擎的外层沙箱、macOS 的 Seatbelt 沙箱、Claude Code 自带的沙箱，backlog E-23，v0.57）是提议，代码和这次修改在同一个 PR 里，等工程师审查。D-68（多节点：总控和节点，backlog D-18，v0.58；节点状态 v0.59；汇总和通知 v0.61）是提议，代码和这次修改在同一个 PR 里，等工程师审查。剩下的是 Slack 真实验收（M2-5，按 `docs/ip/m2-acceptance.md` 第 4 节做），以及第 7 节的待定问题。

## 0. 怎么改这份文档

分工：**Claude 写代码、改这份规格、推 PR；维护者审查、合并，并拍板待定问题。** 需要维护者提供的东西（API key、Slack 工作区等）写在各项的“依赖”里。

每条决定有编号（`D-xx`），每个待定问题有编号（`Q-xx`），编号一旦用过就不再复用。

| 状态 | 含义 |
| --- | --- |
| 提议 | 写下来了，还没人确认 |
| 已定 | 维护者确认，可以照着写代码 |
| 已实现 | 代码已合并，后面写上 PR 号 |
| 作废 | 不再采用。不删除，用 ~~删除线~~ 划掉，写明原因和替代它的条目 |

规则：

1. 改接口、改表结构、改对外行为：先在这里改对应条目，状态退回“提议”，评审通过后改为“已定”。
2. 实现某条决定的 PR，合并前把它改成“已实现（#PR 号）”。
3. 待定问题定下来以后，在问题下面写结论，再把结论写进对应的决定，问题标为“已关闭”。
4. 每次修改在文末“修订记录”加一行。

---

## 1. 范围与顺序

**本阶段要做的事：**

| 编号 | 内容 | 负责 | 依赖 | 状态 |
| --- | --- | --- | --- | --- |
| M2-0 | `ip-core` 新增两个字段：系统消息类型 `notice`、渠道来源 `via`（D-26、D-27） | Claude | — | 已实现（#20） |
| M2-1 | 通用渠道接口、四张表、投递器、假渠道、渠道测试 T1–T11（第 3 节） | Claude | M2-0 | 已实现（#24） |
| M2-2 | Slack 渠道，用 Socket Mode（第 4 节） | Claude | M2-1 | 已实现（#25），用假 Slack 服务器验证 |
| M2-3 | MCP 服务端：把组织工具开放给外部引擎（第 5 节） | Claude | — | 已实现（#21） |
| M2-4 | 引擎接口和 Codex 引擎，只给运维测试岗位用（第 6 节） | Claude | M2-3 | 已实现（#22），先用假 codex 验证；2026-11-14 用真实 Codex 跑通过一次示例项目（M2-6） |
| M2-5 | 真实验收：在 Slack 线程里提需求，经协调员派给宏观研究员，交回报告，结论回到 Slack 线程（同时完成 M0、M1 的真实验收） | Claude | M2-2、维护者提供 Slack 工作区（按 `examples/slack/manifest.yaml` 建好应用）、两个 Slack 令牌和模型 API key | 完成（2026-11-16，[记录](acceptance-2026-11-16-slack.md)）：真实工作区里手册第 4 节的 Slack 链路都符合。经本机转发器连接（Socket Mode 不走代理），回复里没有真实数据，私有频道和私信没验 |
| M2-6 | 真实验收：用真实 Codex 跑 `examples/ops-demo`，经历跑测试失败 → 修复 → 复跑通过 → 写报告 → 交回 | Claude | M2-4、维护者提供 Codex API key | 完成（2026-11-14，`codex-cli 0.169.0`，见 `docs/ip/acceptance-2026-11-14-codex.md`）。消息从控制台发，没经 Slack；还没在真实项目上跑过；续接会话时用量重复记账 2026-11-16 修了（backlog E-10，只用假 codex 测过） |

M2-1 和 M2-3 改的文件基本不重叠，可以同时做。

**本阶段不做：**

- 飞书、邮件：通用接口留出位置，等有真实用户再接。
- `ip-browser` 自研版：需要浏览器的岗位先在 `mcp_servers` 里配 Playwright MCP。注意 MCP 子进程不在沙箱里。2026-11-24 定了具体做法（D-39）：空壳 `ip-browser` 删掉，配法见 [browser.md](browser.md)。
- Claude Code 引擎：原来不在本阶段，2026-11-21 做了，套用第 6 节的同一个 `Engine` 接口（D-36，backlog E-6）。
- Slack 里逐字输出：第一版回复写完一次发出，见 Q-07。

---

## 2. 现有代码的接入点

| 用途 | 位置 | 说明 |
| --- | --- | --- |
| 收到消息后的处理 | `ip-server/src/work.rs` 的 `send` | 已包含路由、拿不准时发审批卡片 |
| 卡片被点击 | `ip-server/src/work.rs` 的 `resolve_approval` | 卡片只能被选定一次，这一点已经保证 |
| 往外发的事件 | `ip-store` 的 `events` 表，按 `seq` 递增 | 事件类型：`message.appended`、`task.put`、`approval.created`、`approval.resolved`、`setting.put` |
| 实时通知 | `Runtime::subscribe()` | 有损：订阅者跟不上会收到 `Lagged`，只能用来唤醒投递器 |
| 找派活对话 | `Task.origin_thread_id`，`Store::task_by_thread` | 执行对话可以顺着这条链找回最初提需求的对话 |
| 一轮工作 | `ip-runtime/src/agent.rs` 的 `steps()` | 引擎从这里替换 |
| 组织工具 | `ip-runtime/src/work_tools.rs` 的 `specs()` 和 `call(shared, me, thread, ..)` | MCP 服务端直接复用 |

---

## 3. 通用渠道接口（`ip-connectors`）

### 3.1 概念

- **渠道**：`ip.yaml` 里 `channels` 下的一项，比如 `slack`。名字在组织内唯一。
- **外部会话**：渠道里的一段对话，用一个字符串 key 表示，格式由各渠道自己决定。Slack 用 `<team>/<channel>/<thread_ts>`。
- **绑定**：一个外部会话对应一个 `ThreadId`。可以记住一个“粘住”的员工，同一会话里的后续消息都交给他，不再重新路由。

### D-01 依赖方向 · 已实现（#23、#24）

`ip-connectors` 只依赖 `ip-core`，再加 HTTP 和 WebSocket 客户端，不依赖 `ip-server`。`ip-server` 依赖 `ip-connectors`：启动时创建各渠道，并实现 `Hub`，让渠道把东西交进来。

### D-02 接口形状 · 已实现（#23）

实现在 `ip-connectors/src/lib.rs`。下面的签名为了好读写成 `async fn`；实际上 `Channel` 和 `Hub` 都要能当 `dyn` 用，所以返回 `BoxFuture`，和 `ModelClient` 一样不引入 `async-trait`。和提议相比多了三处：

- `HubError` 分两种：`Rejected(原因)` 表示按规则拒绝，原因要告诉操作的人（见 D-07）；`Failed(原因)` 表示内部错误。
- `Outbound::conversation()` 取出要发到的会话。
- `CancellationToken` 从 `ip_connectors` 重新导出，渠道实现不用自己依赖 `tokio-util`。

```rust
/// 外部会话 key，格式由渠道决定，ip 只当作不透明字符串。
pub struct ConversationKey(pub String);

pub struct Sender {
    pub external_id: String,   // Slack 的 U0123ABC
    pub display_name: String,  // 写进 Author::Human { name }
}

/// 渠道收到的一条消息。
pub struct Inbound {
    pub channel: String,              // ip.yaml 里的渠道名
    pub dedupe_key: String,           // 去重用，由渠道决定（见 D-12）
    pub conversation: ConversationKey,
    pub sender: Sender,
    pub text: String,                 // 已去掉 @机器人 之类的标记
    /// 这条消息能不能开启一段新会话。例如 Slack 频道里只有 @机器人 才算。
    pub may_start: bool,
}

/// 卡片上的一次点击。
pub struct CardClick {
    pub channel: String,
    pub dedupe_key: String,
    pub approval_id: ApprovalId,
    pub choice: u32,
    pub sender: Sender,
}

/// 要发出去的东西。
pub enum Outbound {
    Text { conversation: ConversationKey, text: String },
    Card { conversation: ConversationKey, approval: Approval },
    /// 卡片已被选定：更新原卡片，去掉按钮，写明谁选了什么。
    CardResolved { conversation: ConversationKey, approval: Approval, external_ref: String },
}

/// 发送成功后外部系统给的引用。Slack 是消息的 ts，更新卡片时要用。
pub struct Delivered { pub external_ref: String }

pub enum DeliverError {
    /// 可以重试：网络、限流（带建议等待时间）、5xx。
    Retry { after: Option<Duration>, reason: String },
    /// 重试也没用：会话不存在、机器人被移出频道等。记失败并跳过。
    Permanent(String),
}

/// 一个渠道的实现：Slack、假渠道……
pub trait Channel: Send + Sync + 'static {
    fn name(&self) -> &str;
    /// 连上外部系统，把收到的消息和点击交给 hub，直到 shutdown。断线自己重连。
    async fn run(self: Arc<Self>, hub: Arc<dyn Hub>, shutdown: CancellationToken);
    async fn deliver(&self, out: &Outbound) -> Result<Delivered, DeliverError>;
}

/// 由 ip-server 实现。
pub trait Hub: Send + Sync + 'static {
    async fn message(&self, inbound: Inbound) -> Result<(), HubError>;
    async fn click(&self, click: CardClick) -> Result<(), HubError>;
    // 以下三个是 D-28 加的：确认外部系统之前先存下原始内容，处理完再记结果。
    async fn stash(&self, id: &str, payload: &str) -> Result<bool, HubError>;  // 新存下时 true
    async fn stashed(&self) -> Result<Vec<Stashed>, HubError>;                 // 没处理完的，按收到的先后
    async fn settle(&self, id: &str, settle: Settle) -> Result<(), HubError>;  // Done | Failed(原因) | GaveUp(原因)
}
```

### D-03 收消息流程（`Hub::message`） · 已实现（#24）

实现在 `ip-server/src/channels.rs` 的 `ChannelHub`。用 `channels::start(app, channel, ChannelSettings)` 把一个渠道接到 `App` 上，返回的 `ChannelHandle` 用来停掉它。M2-2 读 `ip.yaml` 的 `channels` 后就调这个函数。实现时的几点说明：

- 写绑定用 `claim_binding`：同一个会话已经有绑定就返回已有的。所以同一会话几乎同时来两条消息时，只有第一条开启对话。
- 发消息走新加的 `work::send_as`，作者带着 `via`，路由按 `Via::key()` 匹配（D-27）。
- ~~去重记录在处理之前写入。所以如果一条消息处理到一半出了内部错误（`HubError::Failed`），外部系统重推时会被当成重复丢掉。这样换来的是不会重复开对话、重复发消息。~~ 作废，改为处理成功后才记，见 D-28（#69：渠道已经确认的消息一出内部错误就永久丢了）。
- `allow` 只按用户过滤（`ChannelSettings::allow_users`）。D-16 里 `allow.channels` 这类和外部会话格式有关的过滤，由各渠道自己做。

1. **去重**：`(channel, dedupe_key)` 在 `channel_inbox` 里已有就直接丢弃。外部系统会重复推送。处理成功（含按规则忽略、拒绝）后才写入，内部错误不写（D-28）。
2. **准入**：发送人或会话不在该渠道的 `allow` 名单里就忽略，不回复。
3. **查绑定** `(channel, conversation)`：
   - **有绑定，且记了员工**：调 `work::send(agent_id = 绑定的员工, thread_id = 绑定的对话)`，不重新路由。
   - **有绑定，但没记员工**（路由卡片还没人选）：只把消息写进对话（`Runtime::post`），等卡片选定。
   - **没有绑定，`may_start = false`**：忽略。
   - **没有绑定，`may_start = true`**：
     1. 先生成新的 `ThreadId`。
     2. 写绑定，`requester` 记为发送人。必须先写绑定再发消息，否则员工的回复可能先于绑定到达投递器，被当成无主对话丢掉。
     3. 调 `work::send(agent_id = 渠道配置的固定员工或 None, thread_id = 新 id)`。
     4. 路由结果有员工时，把员工补进绑定。路由出了审批卡片时，员工留空，卡片选定后补上（见 D-05）。
4. 消息作者写 `Author::Human { name: sender.display_name, via: Some(Via { channel, user_id: sender.external_id }) }`。路由时把 `Via::key()` 作为 `RouteInput.via` 传入（D-27）。

### D-04 往外发的流程（投递器） · 已实现（#24）

每个渠道一个投递器任务：

- **数据从事件日志读，不从广播收。** 从 `events` 表按 `seq` 往后读，读到的位置存在 `channel_cursors`。`Runtime::subscribe()` 只用来唤醒；漏了事件也没关系，另有 5 秒一次的兜底轮询。重启后从保存的位置接着读，不丢事件。
- **游标不能存在 `settings` 表里。** `put_setting` 会写一条 `setting.put` 事件，投递器读到它又会推进游标、再写一条，陷入死循环。所以游标用单独一张表，而且不写事件。
- **选哪些事件、发成什么：**

  | 事件 | 条件 | 发什么 |
  | --- | --- | --- |
  | `message.appended` | 作者是员工、内容是文字、对话有绑定 | `Outbound::Text`，提到的报告再各发一条 `Outbound::Report`（D-38） |
  | `message.appended` | 系统消息，`notice = turn_failed` | `Outbound::Text` |
  | `message.appended` | 其他系统消息（`task_brief`、`task_report`、`approval_answer`） | 不发（D-26） |
  | `message.appended` | 工具调用、工具结果、摘要 | 不发 |
  | `approval.created` | 能找到所属会话（D-06） | `Outbound::Card` |
  | `approval.resolved` | 这张卡片曾在该渠道发出 | `Outbound::CardResolved` |
  | `task.put` | — | 第一版不发 |

- **不重发**：发之前查 `channel_deliveries`，已发过就跳过。发成功后写入记录，再推进游标。如果进程恰好死在“已发出”和“写记录”之间，可能重发一次，这一点接受（至少送达一次）。
- **失败**：遇到 `Retry` 就退避重试（1 秒、2 秒、4 秒……最多 60 秒），游标不前进，后面的消息也不越过它，保证顺序。遇到 `Permanent` 就记一条失败记录，打警告日志，然后跳过。
- **控制台里选定的卡片**：同样会产生 `approval.resolved`，渠道里的卡片也随之更新。点击只有一条处理路径。
- **第一次接入的渠道**：从事件日志的末尾开始投递，不会把以前的历史补发出去。
- **游标**：每批最多读 256 条事件，读完一批记一次游标。中途停下的话，下次会从这批开头重读，靠 `channel_deliveries` 保证不重发。
- **重试等待**：`DeliverError::Retry` 带了建议等待时间时按建议等，没带时按 1、2、4……秒退避，最多 60 秒。
- 投递器另外每 24 小时清理一次 7 天前的去重记录。

### D-05 路由卡片选定后补上员工 · 已实现（#24）

`RouteMessage` 卡片被选定后，`resolve_approval` 会把消息交给某个员工。这时如果该对话有绑定、而绑定里没记员工，就把这个员工补进去。后续消息都交给他。

这一步做在 `work::resolve_approval` 里，所以在控制台里选定也一样会补上。

### D-06 卡片发到哪个会话 · 已实现（#24）

`ask_human` 多数发生在协调员派出的执行对话里。`AgentQuestion.thread_id` 是执行对话，没有绑定任何外部会话。查找规则：

1. 取卡片的对话：`RouteMessage.thread_id` 或 `AgentQuestion.thread_id`。`Question` 类卡片没有对话，只在控制台显示。
2. 这个对话有绑定，就发到这里。
3. 没有绑定，就用 `task_by_thread` 找到它所属的任务，换成 `origin_thread_id` 再查一次。最多往上找 8 层，比委派层数上限（默认 3）留了余量。
4. 一直找不到，就只在控制台显示。

### D-07 谁能点卡片 · 已实现（#24）

每个渠道配置 `approvers`：

- `requester`（默认）：只有开启这段会话的人能点。
- `anyone`：会话里的任何人都能点。
- 用户 id 列表：只有列出的人能点。

不符合的点击不生效：`Hub::click` 返回 `HubError::Rejected(原因)`，渠道把原因只给点击的人看（Slack 用只有本人可见的消息）。这种提示不经过投递器，所以 `Outbound` 里没有对应的变体。理由：运维测试岗位在 `ask_human` 里可能问“要不要重启线上服务”，不能让频道里的任何人都能拍板。

生效的点击调 `resolve_approval` 时，`by` 写成 `<显示名>（<渠道>:<用户 id>）`，审批记录里能查到是谁（D-27）。

被拒绝时的提示是“只有提需求的人能选这张卡片”或“只有指定的审批人能选这张卡片”。卡片已经被别人选过时，`resolve_approval` 的报错（“这张卡片已由 … 选了第 N 项”）也作为 `Rejected` 原样告诉点击的人。

### D-28 确认前持久化，处理成功后才记去重 · 提议（#69）

问题（#69）：Slack 信封先确认、再放进内存队列处理。处理时 `auth.test` 暂时出错，或者 Hub 返回内部错误，都只打日志；Slack 已经收到确认不会重推，进程在确认之后退出也一样，这条消息就永久丢了。而去重记录在处理之前写入（原 D-03），就算重推也会被当成重复丢掉。

- **确认之前先存**：渠道收到信封后先调 `Hub::stash(id, 原始内容)`，返回时已经提交到数据库，再回确认。存不下就不确认，让外部系统重推。存一次是一次本地写，不影响 Slack 3 秒内确认的要求。
- **按顺序处理，暂时失败就重试**：后台任务一个一个处理。`auth.test` 出错、Hub 返回 `Failed` 算暂时失败，`Hub::settle(id, Failed(原因))` 记一次，退避后重试（`RetryPolicy`：默认最多 6 次，间隔 1、2、4、8、16 秒）；成功、按规则忽略、`Rejected` 都算处理完（`Done`）；到次数上限 `GaveUp`，留档不再处理，不挡后面的。重试期间后面的信封照常确认、存下、排队。
- **重启接着处理**：渠道启动时先取 `Hub::stashed()`，再连 Slack；上次确认了没处理完的排在最前面。停止时正在退避的信封留在库里。失败次数跨重启累计。
- **同一个信封只处理一次**：处理完的信封标成 `done`、清掉内容，保留到去重记录的保留期（7 天）满再删。Slack 重推同一个 `envelope_id` 时 `stash` 返回 false，只确认不处理。
- **去重改到处理成功之后**（D-03 第 1 步）：Hub 先只读地查 `channel_inbox`，办完再写；`Failed` 不写，重试时还能办。同一个渠道的消息和点击用一把锁串行处理，查、办、记之间不会插进同一件事的另一次重推，所以重推撞在一起也只派一次活。
- **开会话做到一半的接着开**：绑定写好了、第一条消息没写进对话就出错时（对话是空的、绑定没记员工），重试时按新会话再开一次，不当成“等路由卡片”只记进对话。
- 仍然可能重复的窄窗口：消息已经写进对话、员工已经被叫醒，记去重之前存储出错或进程退出，重启后会再处理一次。要彻底消除得把“写消息”和“记去重”放进同一个事务，牵涉运行时的写入接口，这版没做。
- 新表 `channel_envelopes`（见 D-08），`ip-store` 新增 `stash_envelope`、`pending_envelopes`、`settle_envelope`、`inbound_seen`；`prune_inbound` 同时清理过了保留期的 `done`、`dropped` 信封。
- 测试：`ip-connectors` 的 Slack 测试（`auth.test` 暂时 500 后重试成功、Hub 失败重试到上限放弃、上次没处理完的先处理、退避中停止留到下次）；`ip-server` 的 T12–T14（内部错误后重投照常处理、开会话做到一半接着开、并发重投只派一次）和 Slack 端到端“确认后退出、重启后处理、重推不重复”。都用假 Slack、假模型。

### D-26 系统消息带类型 · 已实现（#20）

`Message` 新增可选字段 `notice`（`ip_core::Notice`），只有系统写的文字消息才带：

| `notice` | 什么时候写 | 写在哪个对话 | 渠道发不发 |
| --- | --- | --- | --- |
| `task_brief` | 派活时的任务说明 | 执行对话 | 不发 |
| `task_report` | 任务完成、受阻、取消时的结果 | 派活的对话 | 不发，协调员随后会汇总 |
| `approval_answer` | 卡片选定后的说明 | 卡片所在的对话 | 不发，卡片本身会更新（D-04） |
| `turn_failed` | 员工这一轮失败（费用用满、模型出错、步数超限） | 当前对话 | 发 |

- 旧消息没有这个字段，读出来是 `None`。值为 `None` 时序列化不写出这个字段，所以存储里的旧数据不变。
- 构造时用 `Message::notice(thread, kind, text)`，服务层用 `Runtime::post_notice`。
- 以后新增一种系统消息，必须带上类型，并在这张表里加一行，写明渠道发不发。

### D-27 渠道用户带来源 · 已实现（#20）

`Author::Human` 新增可选字段 `via: Option<Via>`，`Via { channel, user_id }`。控制台用户没有这一项，构造时用 `Author::human(name)`。

- 界面和提示词里照常显示 `name`。
- 路由规则 `from`：有 `via` 的人只按 `Via::key()`（`<渠道>:<用户 id>`，如 `slack:U012ABCDEF`）匹配，不按名字匹配。渠道里的显示名谁都能改，改成什么都冒用不了按名字写的规则。控制台用户仍按名字匹配。`RouteInput` 为此新增了 `via`。
- 审批记录里怎么写 `by`，见 D-07。

### D-08 表结构 · 已实现（#24）

绑定和任务、审批一样，走事件日志：新增事件类型 `binding.put`，再更新投影表。另外三张表只是运行状态，不写事件。

```sql
-- 外部会话 ↔ 对话。走事件日志（binding.put）。
CREATE TABLE IF NOT EXISTS channel_bindings (
    channel       TEXT NOT NULL,   -- ip.yaml 里的渠道名
    conversation  TEXT NOT NULL,   -- 外部会话 key
    thread_id     TEXT NOT NULL,
    agent_id      TEXT,            -- 粘住的员工；路由卡片未选定时为空
    requester     TEXT NOT NULL,   -- 开启会话的外部用户 id（D-07）
    created_at_ms INTEGER NOT NULL,
    seq           INTEGER NOT NULL,
    PRIMARY KEY (channel, conversation)
) WITHOUT ROWID;
-- 第一版一个对话只绑一个外部会话。
CREATE UNIQUE INDEX IF NOT EXISTS channel_bindings_by_thread ON channel_bindings(thread_id);

-- 收消息去重。只保留 7 天，启动时和每天清理一次。
CREATE TABLE IF NOT EXISTS channel_inbox (
    channel    TEXT NOT NULL,
    dedupe_key TEXT NOT NULL,
    at_ms      INTEGER NOT NULL,
    PRIMARY KEY (channel, dedupe_key)
) WITHOUT ROWID;

-- 确认前存下的原始信封（D-28）。处理完标 done 并清掉内容，放弃的标 dropped；
-- 两种都在去重记录的保留期满后由 prune_inbound 删掉。
CREATE TABLE IF NOT EXISTS channel_envelopes (
    rowid       INTEGER PRIMARY KEY,
    channel     TEXT NOT NULL,
    id          TEXT NOT NULL,               -- Slack 的 envelope_id
    payload     TEXT NOT NULL,
    received_ms INTEGER NOT NULL,
    attempts    INTEGER NOT NULL DEFAULT 0,  -- 失败过几次，跨重启累计
    state       TEXT NOT NULL DEFAULT 'pending',  -- pending | done | dropped
    error       TEXT,
    UNIQUE (channel, id)
);

-- 已发出的东西：防重发，以及更新卡片时要用的外部引用。
CREATE TABLE IF NOT EXISTS channel_deliveries (
    channel      TEXT NOT NULL,
    item         TEXT NOT NULL,   -- message:<id> | card:<approval id> | resolved:<approval id> | report:<会话>:<文件名>:<哈希>（D-38）
    conversation TEXT NOT NULL,
    external_ref TEXT,            -- Slack 消息的 ts；失败时为空
    state        TEXT NOT NULL,   -- sent | failed
    error        TEXT,
    at_ms        INTEGER NOT NULL,
    PRIMARY KEY (channel, item)
) WITHOUT ROWID;

-- 投递器读到事件日志的哪个位置。
CREATE TABLE IF NOT EXISTS channel_cursors (
    channel TEXT PRIMARY KEY,
    seq     INTEGER NOT NULL
) WITHOUT ROWID;
```

`ip-store` 新增的接口：

- `claim_binding(Binding)`：会话还没有绑定时写入，有了就返回已有的。
- `set_binding_agent(channel, conversation, agent)`：只在还没记员工时补上（D-05）。
- `binding(channel, conversation)`、`binding_by_thread(thread)`。
- `events_after(seq, limit)`：返回 `StoredEvent { seq, kind, payload }`。
- `remember_inbound(channel, key)`：返回是不是第一次见到。`prune_inbound(before_ms)` 清理旧记录。D-28 加了只读的 `inbound_seen(channel, key)`。
- D-28：`stash_envelope(channel, id, payload)`、`pending_envelopes(channel, limit)`、`settle_envelope(channel, id, Settle)`。
- `delivery(channel, item)`、`put_delivery(Delivery)`：`Delivery.sent` 为 false 表示永久失败、已跳过。
- `cursor(channel)`、`put_cursor(channel, seq)`。
- `approval(id)`：按 id 查审批卡片，点击时用。

绑定的写入和更新都会写一条 `binding.put` 事件；去重、投递记录和游标都不写事件。

### D-09 假渠道 · 已实现（#23）

`ip-connectors::fake::FakeChannel` 放在 `fake` feature 后面，`ip-server` 的测试打开这个 feature。用法和 `ip-models` 的脚本模型一样：

```rust
let (channel, handle) = FakeChannel::new("fake");
// 把 channel 接到 Hub 和投递器上之后：
let first = handle.say("会话-1", "u1", "点评一下本月 CPI").await?;   // may_start = true，等 Hub 处理完
handle.reply("会话-1", "u1", "再看看 PPI").await?;                   // may_start = false
handle.send(first).await?;                                            // 原样重推，模拟外部系统重复推送
handle.click(&approval_id, 0, "u1").await?;                           // 返回 Hub 的结果，比如 Rejected
let sent: Sent = handle.next(Duration::from_secs(5)).await.unwrap(); // Sent { out: Outbound, external_ref }
let two = handle.take(2, Duration::from_secs(5)).await;               // 按发出的顺序
handle.fail_next(2, DeliverError::Retry { after: None, reason: "限流".into() });
handle.attempts();                                                    // deliver 被调用的次数，含失败的
```

- 用户 `u1` 的显示名是 `用户u1`。
- 每次 `say`、`reply` 的去重 key 都不同。
- 发出去的东西依次拿到引用 `fake-1`、`fake-2`……，测试用它核对 `CardResolved` 是不是更新了原来那张卡片。
- 一个假渠道只能 `run` 一次，模拟重启时新建一个。
- 去重 key 的编号在整个进程里递增（#24 修正）。新建的假渠道不会和之前的撞号；否则模拟重启后的第一条消息会被当成重复推送丢掉。

### D-10 渠道测试 · 已实现（#23 写测试，#24 实现后全部通过）

测试放在 `ip-server/src/channel_tests.rs`，用假渠道加脚本模型，进 CI。

- 测试先于实现写好，共 13 个：T1 多了一个“渠道配了固定员工时不走路由”，T9 拆成名单和 `approvers` 两个。
- 测试只通过文件开头的 `attach(app, channel, settings)` 接触 M2-1 的代码。`Settings` 对应 D-16 的 `allow`、`approvers`、`agent`。其余用的都是已有接口：存储、运行时、`work::resolve_approval`。
- #24 把 `attach` 接上了 `channels::start`，去掉了 `#[ignore]`。13 个测试全部通过，连跑 5 遍都稳定，每遍约 2.6 秒。
- 测试不读 D-08 的表，只看渠道收到了什么、对话里存了什么，所以表结构和存储接口怎么定，不影响这些测试。

| 编号 | 场景 |
| --- | --- |
| T1 | 新会话按路由分派，回复回到同一会话 |
| T2 | 同一会话追问，交给同一个员工，不重新路由 |
| T3 | 路由拿不准 → 卡片发到会话 → 点击 → 交给选定岗位，绑定补上员工 |
| T4 | 协调员派活 → 执行员工 `ask_human` → 卡片出现在最初的会话 → 点击 → 执行员工继续 |
| T5 | 在控制台选定卡片后，渠道里的卡片同步更新 |
| T6 | 同一条消息推送两次，只处理一次 |
| T7 | 重新打开存储、重建投递器后，不重发也不漏发 |
| T8 | 发送失败后重试，顺序不乱；永久失败的跳过，后面的照常发 |
| T9 | 名单外的人发消息被忽略；不符合 `approvers` 的点击不生效 |
| T10 | 执行对话里的工具调用、执行员工的回复不发到渠道 |
| T11 | 绑定的对话里只有 `turn_failed` 系统消息发到渠道，任务回报和选定说明不发 |
| T12 | Hub 内部出错的消息不记去重，渠道重试时照常处理；成功后再推才算重复（D-28） |
| T13 | 开会话时绑定写好了、第一条消息没写进去：重试时接着开会话（D-28） |
| T14 | 同一条消息同时交三次，只派一次活（D-28） |

---

## 4. Slack 渠道

### D-11 接入方式：先做 Socket Mode · 已实现（#25）

- Socket Mode 用 WebSocket 接收事件，主机不需要公网 HTTPS 入口，适合客户在自己的云主机和自己的 Slack 工作区里各建一个应用。
- 限制：用 Socket Mode 的应用不能上架 Slack Marketplace。我们是每家客户自建应用，不受影响。
- 需要上架或多工作区分发时，再加 HTTP Events API（Q-06）。
- 流程：
  1. 用应用级令牌（`xapp-`，权限 `connections:write`）调 `apps.connections.open`，拿到 wss 地址并连上。
  2. 每个收到的信封都要在 3 秒内回 `{"envelope_id": ...}` 确认。先确认，再异步处理。D-28 改为先存下、再确认、再异步处理。
  3. 收到 `disconnect` 就重新调 `apps.connections.open` 换新地址；断线后退避重连。
- 第一版只支持一个 ip 进程连一个 Slack 应用（Q-08）。
- 不用第三方 Slack SDK。用到的接口只有七八个，自己写一层薄封装：`tokio-tungstenite`（rustls）加现有的 `reqwest`。
- 实现在 `ip-connectors/src/slack.rs`。每个信封先回 `envelope_id` 确认，再交给后台任务按顺序处理，处理慢的消息不会耽误确认。断线后按 1、2、4…… 秒退避重连，最多等 30 秒；收到 `disconnect` 立即重连。
- 主机只能经代理出网时，WebSocket 连接按环境变量走代理，见 D-37。

### D-37 Socket Mode 经 HTTP 代理连接（backlog E-12）

问题（2026-11-16 真实验收发现）：Web API 调用（`reqwest`）读 `HTTPS_PROXY`，Socket Mode 的 WebSocket（`tokio_tungstenite::connect_async`）不读。只能经代理出网的主机上 `ip check` 能过，`ip serve` 连不上 Slack。

- **读哪些环境变量**：和 reqwest 用同一套规则，都由 hyper-util 的 `Matcher::from_env` 解析（reqwest 本来就依赖 hyper-util，没有新增 crate）。`wss://` 看 `HTTPS_PROXY`/`https_proxy`，`ws://` 看 `HTTP_PROXY`/`http_proxy`，都没设时用 `ALL_PROXY`/`all_proxy`；`NO_PROXY`/`no_proxy` 里的主机直连（规则同 curl：域名后缀、IP、CIDR、`*`）。进程启动、创建 Slack 渠道时读一次。`ip.yaml` 没有新配置项。
- **怎么连**：要走代理时先连代理，发 `CONNECT <主机>:<端口> HTTP/1.1`，代理回 2xx 后在这条隧道上做 TLS 和 WebSocket 握手。TLS 是端到端的，代理只看到主机名和端口。连代理加等它回应最多 30 秒。
- **建连超时**：每次从请求 `apps.connections.open` 到 WebSocket 握手完成合计最多 60 秒（直连和代理都适用）。即使 CONNECT 返回 200，上游 TLS 或升级握手仍可能挂起。超时后按已有退避重新取地址并建连。停止服务可以取消建连。已建立的长连接、信封落库与确认不使用此计时器。
- **认证**：代理地址里带用户名密码（`http://用户:密码@主机:端口`，特殊字符用百分号编码）时，用 `Proxy-Authorization: Basic …` 发给代理。日志和报错里只写代理的主机和端口，不写凭据。连上时的日志写明是直连还是经哪个代理。
- **TLS 信任**：tokio-tungstenite（`rustls-tls-native-roots`）和 reqwest（rustls-platform-verifier）在 Linux 上都用 rustls-native-certs 读根证书，`SSL_CERT_FILE`、`SSL_CERT_DIR` 两边都认。容器用自定义 CA 时，设好这两个变量，Web API 和 WebSocket 一起生效。
- **报错**：代理回 407 时，分“没给用户名密码”和“用户名密码不对”两种提示；回 403 时提示检查代理的放行名单；其他状态码原样带上；连不上代理、超时、代理地址是 `https://` 或 `socks5://`（暂不支持，只支持 `http://` 代理）都单独说明。这些都是连接失败，照常退避重连。
- **本机转发器**：2026-11-16 验收时用的本机转发器不再是必须的，只作为代理不允许 `CONNECT` 时的退路。
- 实现在 `ip-connectors/src/ws_proxy.rs`。
- 测试：`ws_proxy` 的单元测试用本地假代理（接受 `CONNECT`、转发到本地假 WebSocket 服务器）测经代理连通、Basic 认证、`NO_PROXY` 直连、按协议选代理、407 和 403 的报错（不含凭据）、不支持的代理协议、代理连不上；Slack 测试 `socket_mode_connects_through_http_proxy` 经假代理连假 Slack，事件照常收到和确认。模拟代理在 CONNECT 成功后挂起握手，`shutdown_interrupts_stalled_proxy_handshake` 验证停止请求会结束等待，`stalled_proxy_handshake_expires` 验证旧隧道关闭并重新发起 CONNECT。

#### E-12 隔离验收（[#135](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/135)）

1. 在专用测试工作区或频道使用独立的 Socket Mode 应用。限制测试频道和员工，把测试令牌留在进程环境。不要复用在线应用，避免多个客户端争收事件。
2. 测试进程只保留回环网络，HTTP CONNECT 代理经独立的本机套接字出网。保持 Slack 默认 API 地址和端到端 TLS 校验。确认绕过代理时不能直连，设置 `HTTPS_PROXY` 后 Slack API 可达，`NO_PROXY` 只含回环地址。
3. `ip check` 只验证凭据和取地址。启动 `ip serve` 后，还需看到 Socket Mode 经代理建连的记录。用测试账号在准入频道提及机器人，发送唯一标记，检查收到的事件、原线程内唯一的对应回复。只记录脱敏结果，不保存连接票据、代理凭据或消息原文。
4. 停止测试实例，移除测试库与代理，清理测试令牌副本。独立工程师另行复核外部渠道路径。

2026-12-30 UTC 云端预检：Linux x86_64，单独的 PostgreSQL 17 测试库，普通用户、仅回环网卡。IPv4 与 IPv6 均无外部路由，绕过代理的 Slack 请求失败。经 CONNECT 访问 Slack `api.test` 成功，WebSocket 域名的 HTTPS 探测返回 200。未带应用令牌的自检和健康检查通过。以上仅验证隔离与传输，真实应用收发仍待完成。

### D-38 回复里提到的报告作为文件发进线程 · 提议（backlog E-13）

问题（2026-11-16 真实验收发现）：员工回复里写的 `reports/<文件名>.md` 是它工作目录里的相对路径。在 Slack 里，写成 Markdown 链接的会变成点不开的链接，没写成链接的只是一段文字，看回复的人拿不到报告。控制台和 App 能点开（F-4、F-14），渠道没有对应的办法。

不采用的做法：回复里放控制台的链接。Slack 里的人多数没配对过设备，主机也不一定有对外的地址。

**分工**：认报告、读文件、改写文字放在投递器（`ip-server/src/channels.rs`），和渠道无关；渠道只负责把一份 Markdown 文件发进会话。以后接飞书、邮件，只要实现新的 `Outbound` 变体。

**1. 接口（`ip-connectors`，D-02 的补充）**

```rust
pub enum Outbound {
    // …原有三种不变…
    /// 一份报告：作为文件发进会话。渠道发不了文件时，可以把正文当文字发（见第 4 条）。
    Report {
        conversation: ConversationKey,
        filename: String,   // 不带目录，如 2026-11-16-cpi.md
        title: String,      // 报告第一个一级标题，没有就用文件名
        markdown: String,   // 正文，UTF-8，不超过 reports::MAX_READ_BYTES
    },
}
```

`Delivered.external_ref` 对报告来说是外部系统里的文件 id（Slack 的 `F…`）。

**2. 投递器认报告（D-04 的补充）**

只看会发进渠道的员工文字消息（D-04 表里第一行），系统消息（`turn_failed`）不看。

- **认哪些**：和控制台 `web/src/markdown.js` 的规则一致：正文、Markdown 链接的地址、行内代码里出现的 `reports/<文件名>.md`；前面紧挨着路径字符的（比如 `/tmp/x/reports/a.md`）不算。文件名的规则沿用 `reports::valid_name`。同一条消息里重复提到的只算一次，按第一次出现的先后排。
- **找谁的工作目录**：先找写这条消息的员工；他没有这份报告时，在其他员工里找，正好一位有就用他的，零位或多位都不附。读文件一律走 `reports::read_in`（挡子目录、`..`、隐藏文件、符号链接，核对真实路径），不另写一套。读文件在 `spawn_blocking` 里做。
- **附几份**：一条消息最多附 3 份，多出的只改写文字、不附。读出来被截断（超过 1 MB）的不附。
- **改写文字**：只改写地址是报告路径的 Markdown 链接，`[链接文字](reports/x.md)` 改成 ``链接文字（附件 `x.md`）``；没附上的（找不到、太大、超过 3 份）改成 ``链接文字（`reports/x.md`）``。不是链接的提法不动。改写只影响发进渠道的那份文字，对话里存的原文不变。
- **顺序和防重发**：一条消息先发文字（条目名照旧 `message:<消息 id>`），再按顺序发各份报告，条目名 `report:<会话>:<文件名>:<正文 SHA-256 的前 16 个十六进制字符>`。这样同一会话里同一份报告、同一个版本 7 天内只发一次（沿用 D-04 每日清理任务，只清理 `channel_deliveries` 中超过 7 天的报告条目）；报告改过以后再被提到会再发一次。不加新表，`channel_deliveries.item` 的注释补上 `report:…`。
- **失败**：和其他条目一样。`Retry` 退避重试、不越过；`Permanent` 记失败、打警告、跳过，不影响已经发出的文字。失败记录也占着这个条目名，所以同一会话里同一版本的报告 7 天内不会再试；报告改过以后照常再发。
- 重启后重读同一批事件时，报告按发送时磁盘上的内容读，可能比当初回复时新。接受。

**3. Slack 怎么发文件（D-14 的补充）**

`files.upload` 已停用，用三步上传：

1. `files.getUploadURLExternal`（表单参数 `filename`、`length`）拿 `upload_url` 和 `file_id`。
2. 把正文原样 `POST` 到 `upload_url`。这一步不带机器人令牌，不跟随重定向；`upload_url` 必须是 `https`，主机名是 `slack.com` 或其子域，不能带用户名密码。只有在测试和 `fake` feature 下，才另外放行和 `api_url` 同源的 `127.0.0.1` 地址（发布版的 `ip` 不开 `fake`）。走同一个 `reqwest` 客户端，所以代理规则照旧。
3. `files.completeUploadExternal`（JSON：`files: [{ id, title }]`、`channel_id`、`thread_ts`），文件出现在线程里。

错误按 D-14 分可重试和永久失败。第 2 步上传成功、第 3 步失败后重试时，从第 1 步重新来（旧的 `file_id` 没完成，Slack 会自己清掉）。

**4. 没有 `files:write` 权限时**

已经装好的应用没有这项权限，要在 Slack 后台加上并重装。没重装时，第 1 步会回 `missing_scope`。这时不算失败：在线程里把正文当文字发出去，开头一行 ``**<标题>**（`<文件名>`。应用还没有 files:write 权限，正文直接贴在这里）``，太长就按 D-14 的规则切成几条。每个渠道第一次遇到时打一条警告日志，写明要在 Slack 后台加 `files:write` 并重装应用。

**5. 应用配置和自检**

- D-15 的机器人权限加 `files:write`，`examples/slack/manifest.yaml` 同步。
- `ip check` 的 Slack 一项读 `auth.test` 回应头里的 `x-oauth-scopes`。缺 `files:write` 时这一项照常通过，另外附一句提醒，说明报告会贴成文字，要加权限并重装应用。回应里没有这个头时不提醒。
- 验收手册和 Slack 部署说明加一句：老应用要补 `files:write` 并重装。

**6. 测试和基准**

- 假 Slack（`fake::slack`）支持三步上传，记下上传的正文。
- `ip-connectors/src/slack/tests.rs`：三步上传的请求和字段、`missing_scope` 时退成文字、长报告切条、`upload_url` 不是 Slack 的地址时拒绝、错误分类。
- `ip-server` 的渠道测试：认报告的规则（正文、链接、行内代码、前面带路径的不算、去重、顺序）、链接改写、先找作者再找唯一的其他员工、零位或多位时不附、最多 3 份、超过 1 MB 不附、`..` 和符号链接不附、同一会话同一版本只发一次、改过以后再发、报告发失败不影响文字。
- `slack_tests.rs` 端到端：假模型写一份报告、回复里提到它，线程里先出现改写过的回复，再出现文件。
- 基准：认报告和改写文字是每条发往渠道的员工消息都要走的路径，在 `ip bench` 里加一项（没有合适的就新开 `ip bench deliver`），目标值实现时定，写进 `rust/README.md`。
- 只能用假 Slack 测；真实工作区里上传和 `missing_scope` 的提示要等下一次 Slack 真实验收（A-5 或 M2-5 重跑）再算验过。

**7. 敏感路径**

改的是 `ip-connectors/` 和 `ip-server/src/channels.rs`，属于“外部渠道”。报告正文会发到这个线程所在的 Slack 工作区，和回复本身去的是同一个地方；Slack 按工作区的保留策略存这些文件。PR 要一位工程师读过代码再合并。

### D-12 会话怎么划分 · 已实现（#25）

- 会话 key：`<team_id>/<channel_id>/<thread_ts>`。顶层消息的 `thread_ts` 就是它自己的 `ts`，机器人总在这个线程里回复。
- **频道**：只有 @机器人 的顶层消息能开启会话（`may_start = true`）。已绑定的线程里，名单内的人继续说话不用再 @。
- **私信**：规则相同，每条顶层私信开启一段新会话，回复在线程里（Q-01）。
- 去重 key 用 `msg:<channel_id>:<ts>`，不能只用 `event_id`。同一条 @机器人 的消息会同时触发 `app_mention` 和 `message.*` 两个事件，两者的 `event_id` 不同。卡片点击用 `click:<action_ts>:<user>`。
- 实现时补充的两条：
  - `message` 事件的文字里含 `<@机器人>` 时，也算能开启会话。否则 `message` 事件先到、按“不能开启会话”被忽略并记下去重 key，紧跟着的 `app_mention` 会被当成重复丢掉。现在两个事件解析出来完全一样，先到的生效。
  - 已有的线程里 @机器人，也能开启会话，会话就是这个线程。私信线程里的回复不能开启会话，只在已绑定时生效。

### D-13 收消息时过滤 · 已实现（#25）

- 忽略带 `bot_id` 的消息、`user` 是机器人自己（启动时用 `auth.test` 取得）的消息，以及 `message_changed`、`message_deleted`、`channel_join` 等子类型。这样机器人不会回复自己，也不会跟别的机器人互相回复。
- 去掉文字里的 `<@机器人id>`。
- 发送人的显示名用 `users.info` 查，缓存 24 小时，存在内存里即可。依次取 `profile.display_name`、`profile.real_name`、`real_name`、`name` 里第一个非空的；查不到时用用户 id。
- 只 @ 了机器人、没写别的字的消息，忽略。
- 子类型里只放行 `thread_broadcast` 和 `file_share`，其余（编辑、删除、进出频道等）都忽略。
- 配置里的 `allow.channels` 在这一层过滤；`allow.users` 由 Hub 过滤（D-03）。

### D-14 往外发 · 已实现（#25）

- **文字**：调 `chat.postMessage`，带 `thread_ts`。员工写的是标准 Markdown，Slack 的 mrkdwn 语法不同。优先用 Slack 的 `markdown` 块，太长就按段落切成几条发。具体长度上限开工时对照 Slack 文档核对。
- **卡片**：用 Block Kit 拼：
  - 一个 section 放问题和理由。
  - 一个 actions 块，每个选项一个按钮：`action_id = ip_choice_<序号>`，`value = <approval_id>:<序号>`，推荐项用 `style: primary`。
  - 一个 context 块写各选项的后果。
- **卡片选定后**：用 `chat.update`（借助记下的 ts）去掉按钮，改成“<名字> 选了 <选项>”。
- ~~**收到消息时**：给原消息加一个 :eyes: 表情（`reactions.add`），表示收到了。~~ 作废：渠道不知道 Hub 是受理了还是忽略了这条消息（名单外、未绑定的线程等），加了表情会让被忽略的消息也显示“已收到”。等以后 `Hub::message` 能返回是否受理时再加。第一版也不发“正在处理”之类的文字。
- 文字超过 11,000 字时按段落切成几条发（`markdown` 块一条消息总共 12,000 字的上限留了余量）。工作区不认 `markdown` 块（返回 `invalid_blocks`）时，退回纯文字重发一次，回复不会丢。
- mrkdwn 文字里的 `&`、`<`、`>` 都转义；按钮文字截到 75 字，section 截到 3,000 字以内。
- Web API 的错误：网络错误、HTTP 429（带 `Retry-After`）、5xx，以及 `ratelimited`、`internal_error`、`fatal_error`、`service_unavailable`、`request_timeout` 都算可重试；其余（比如 `channel_not_found`、`not_in_channel`）算永久失败。
- **限流**：同一个频道每秒大约只能发一条。投递器本来就是一个渠道顺序发，遇到 429 按 `Retry-After` 等待（对应 `DeliverError::Retry`）。

### D-15 Slack 应用配置 · 已实现（#25）

仓库里提供 `examples/slack/manifest.yaml`，客户在 Slack 后台用它一键建应用。开工时对照 Slack 文档核对下面的清单：

- 机器人权限：`app_mentions:read`、`chat:write`、`channels:history`、`groups:history`、`im:history`、`users:read`，D-38 提议再加 `files:write`（不加表情，所以不需要 `reactions:write`，见 D-14）
- 订阅事件：`app_mention`、`message.channels`、`message.groups`、`message.im`
- 打开交互（按钮点击会通过 Socket Mode 送达）
- 应用级令牌：`connections:write`

### D-16 `ip.yaml` 配置 · 已实现（#25）

```yaml
channels:
  slack:
    kind: slack
    bot_token_env: SLACK_BOT_TOKEN      # xoxb-…，密钥只放环境变量
    app_token_env: SLACK_APP_TOKEN      # xapp-…，Socket Mode 用
    allow:                              # 省略表示工作区里所有人、所有频道
      users: [U012ABCDEF]
      channels: [C012ABCDEF]
    approvers: requester                # requester | anyone | [U012ABCDEF, …]
    # agent: macro-1                    # 可选：这个渠道的消息都交给固定员工，不走路由
    # api_url: https://slack.com/api    # 一般不用改；测试里指向假服务器
```

实现时补充：

- 渠道名只能用字母、数字、`-`、`_`。它会出现在 `<渠道>:<用户 id>` 里，所以不能有冒号。
- `approvers` 写错、`agent` 指向不存在的员工，启动时拒绝。
- 令牌只能写环境变量名。环境变量没设置时拒绝启动。
- 渠道在 `App::from_config` 里接入，关闭服务时先停掉渠道，再停员工。

### Slack 测试和验收

已实现（#25），用假 Slack 服务器（`ip-connectors::fake::slack`，`fake` feature）。它模拟 Web API 的几个方法和 Socket Mode 的 WebSocket，CI 不依赖真实的 Slack。

- `ip-connectors/src/slack/tests.rs`：
  - 事件怎么变成交给 Hub 的消息：@机器人、同一条消息的两个事件、线程接话、别的机器人、自己、编辑、私信、名单外频道。每个信封都确认；显示名和机器人身份都有缓存。
  - 点击交给 Hub，被拒绝的点击只给点的人看原因，别的按钮不理。
  - 发文字（`markdown` 块、按段落切开、`invalid_blocks` 时退回纯文字）、发卡片（按钮、推荐项高亮、转义）、更新卡片。
  - 错误分成可重试和永久失败。
  - 收到 `disconnect` 后重连。
- `ip-server/src/slack_tests.rs`：
  - 端到端：从 `ip.yaml` 的配置建出渠道，在频道里 @机器人 → 宏观研究员回复到同一线程 → 规则不命中时发卡片 → 别人点不生效、只告诉他本人 → 提需求的人点了以后，原卡片更新、员工接手回复 → 名单外的频道不理会。
  - `channels` 配置的解析和各项校验。
- 真实验收（M2-5）：在真实工作区里人工走一遍 T1–T5，再完成真实模型的端到端流程。Slack 的接口和字段名原来是按资料写的；2026-11-16 在真实工作区的公开频道里走了一遍（[记录](acceptance-2026-11-16-slack.md)），用到的接口（`auth.test`、`apps.connections.open`、`users.info`、`chat.postMessage`、`chat.postEphemeral`、`chat.update`）和事件字段都对得上，没有改 `slack.rs`。私有频道和私信没验。

---

## 5. MCP 服务端（`ip-mcp` 的服务端部分）

目的：Codex 这类外部引擎有自己的工具循环，调不到 ip 的组织工具。ip 开一个 MCP 服务端，引擎连进来用。

### D-17 传输方式 · 已实现（#21）

在现有的 axum 服务上挂 `/mcp`，用 Streamable HTTP，即 rmcp 的 `transport-streamable-http-server` feature。Codex 在 `mcp_servers.<名字>` 里配 `url`，令牌通过 `bearer_token_env_var` 指定的环境变量传入。

- 服务是无状态的：不发会话 id，每个请求单独处理，回复用 JSON。
- 请求先在 HTTP 层检查令牌，没有令牌或令牌无效直接返回 401，不进 MCP 协议层。
- 只接受本机的 `Host`（`localhost`、`127.0.0.1`、`::1`），这是 rmcp 默认的 DNS rebinding 防护。它查的是请求里的主机名，不是连接的来源地址，不能当成“只有本机能连”的保证；能不能从别处连到，取决于监听地址、端口发布和反向代理（见 `rust/README.md`）。引擎和 ip 跑在同一台机器上，用 `http://127.0.0.1:<端口>/mcp` 连接。
- 协议层在 `ip_mcp::server`（`http_service`、`TurnTools`），挂载和 401 检查在 `ip-server/src/mcp.rs`。

### D-18 每轮一个令牌 · 已实现（#21）

- 引擎每开始一轮，运行时生成一个随机令牌，绑定 `(agent_id, thread_id)`。这一轮结束后令牌作废，另留 60 秒宽限。
- 接口：`Runtime::grant_turn(agent, thread, ttl)` 签发，`Runtime::end_turn(token, TURN_TOKEN_GRACE)` 结束，`Runtime::turn_token_valid(token)` 检查。
- 签发时必须给最长期限 `ttl`（引擎传 `turn_timeout_secs` 再留点余量），到期自动作废。引擎异常退出、没来得及结束这一轮，也不会留下长期有效的令牌。结束一轮只会缩短期限，不会延长。
- 令牌是 `ipt_` 加 256 位随机数的十六进制。
- 令牌只存在内存里，进程重启后全部失效。
- `/mcp` 只认这种令牌，不认控制台的访问令牌。
- 工具调用时由令牌得到“我是谁、在哪个对话”，再调 `work_tools::call(shared, me, thread, name, args)`。员工不能冒充别人，也不能在别的对话里派活。

### D-19 开放哪些工具 · 已实现（#21）

- 组织工具：`create_task`、`update_task`、`list_tasks`、`ask_human`。
- 该岗位能用的数据工具：`data_catalog`、`data_series`。
- 岗位开了记忆时的三个记忆工具：只读的 `memory_search`、`memory_read`，和人明确要求时记一条更正的 `memory_note`。都只碰本岗位的（`context-memory-design.md` 5.5、5.6）。
- 该岗位能用的外部 MCP 工具，由 ip 转发。这样权限只在 `ip.yaml` 一个地方管，密钥也不交给引擎。
- 不开放 shell 和文件工具，Codex 有自己的。调这些名字会得到工具级错误“没有工具 …”。
- 实现上，员工自己的循环和 MCP 服务端用的是同一套工具（`ip-runtime` 的 `OrgTools`），两边开放的工具和权限不会分叉。
- MCP 服务端不往对话里写工具调用消息，由引擎那边统一记录（D-24），避免记两遍。
- `ask_human` 的返回语义和内置循环一样：“卡片已发出，人选定后结果会写进对话并叫回你；现在结束这一轮。”

### MCP 服务端测试

已实现（#21）：

- `ip-server/src/mcp_tests.rs`：用 rmcp 的 Streamable HTTP 客户端连本进程的 `/mcp`。
  - 列出的工具正好是四个组织工具。
  - `create_task` 建出的任务记在令牌对应的员工名下，派活对话是令牌对应的对话。
  - `ask_human` 的卡片记在令牌对应的员工和对话名下（D-06 靠它找回会话）。
  - 调 `shell` 得到工具级错误。
  - 一轮结束后，同一连接上的调用被拒绝。
  - 没有令牌、随便写的令牌、控制台的访问令牌，都在 HTTP 层得到 401；给不存在的员工签发令牌会报错；令牌到期作废，结束一轮不会延长期限。
- `ip-runtime` 的 `turn_tokens_expose_org_and_data_tools_but_not_workspace_tools`：员工有工作目录和数据源时，开放的工具包含数据工具、不含 shell 和文件工具；`write_file` 调不动，文件没有写出来。
- 员工身份由令牌决定，工具参数里没有可以指定员工的地方，所以拿 A 的令牌没法以 B 的身份操作。

---

## 6. 外部引擎：Codex、Claude Code、Antigravity（`ip-engines`）

### D-20 引擎接口 · 已实现（#22）

- `ip-runtime::engine` 定义 `Engine` 接口。员工的 `AgentSetup.engine` 有值时，每一轮交给引擎；没有时照旧走内置循环。
- 和提议的不同：内置循环没有包装成 `BuiltinEngine`。它和引擎走的是两条路径，硬套同一个接口只会多一层转发。
- `ip-engines` 依赖 `ip-runtime` 实现 Codex 引擎，由 `ip-server` 在启动时按配置连起来。
- 运行时负责引擎前后的事：查预算、挑出上一轮之后的新消息、签发本轮令牌、记账、保存会话。引擎只管跑这一轮，并通过 `sink` 把过程写回对话。

```rust
pub trait Engine: Send + Sync + 'static {
    fn kind(&self) -> &str;               // 如 "codex"，写进引擎会话表
    fn turn_timeout(&self) -> Duration;   // 本轮令牌的期限据此确定
    fn turn<'a>(&'a self, ctx: TurnContext<'a>) -> BoxFuture<'a, TurnReport>;
}

pub struct TurnContext<'a> {
    pub agent: &'a Agent,
    pub role: &'a Role,
    pub thread: &'a ThreadId,
    pub workspace: Option<&'a Path>,
    pub session: Option<&'a str>,     // 引擎在这个对话里已有的会话；None 表示第一轮
    pub session_usage: Usage,         // 这个会话到上一轮为止累计报告的用量；没有会话时全是 0（v0.20）
    pub system_prompt: &'a str,       // 组织规则、岗位说明、同事名单
    pub input: &'a str,               // 上一轮之后的新消息（不含引擎自己写的），已整理成文字；换了执行方时前面有交接摘要（D-66）
    pub mcp: Option<McpGrant>,        // 本轮的 /mcp 地址和令牌（D-18）
    pub sink: &'a dyn TurnSink,       // 以员工的名义写消息
}

pub struct TurnReport { pub steps: u32, pub usage: Usage, pub cost_usd: f64,
                        pub session_usage: Option<Usage>,   // 会话到这一轮为止的累计用量；None 表示这一轮没拿到（v0.20）
                        pub session_id: Option<String>, pub error: Option<String> }
```

`TurnReport` 用 `error` 字段表示失败，而不是返回 `Result`：这样即使一轮失败，已经产生的用量也能如实记账。

### D-21 只给运维测试岗位用 · 已实现（#22）

和提议的不同：配置放在顶层的 `engines` 下，键是岗位 id，不写进岗位定义里。原因是岗位（`ip_core::Role`）是领域类型，前端也用；而引擎配置是部署细节（可执行文件路径、密钥变量名、价格），和 `endpoints` 是一类东西。这样岗位定义和前端类型都不用改。

```yaml
engines:
  ops-tester:
    kind: codex
    command: codex                 # 可执行文件，默认 codex
    model: <Codex 模型名>          # 传给 codex -m；省略时用 Codex 的默认模型
    api_key_env: CODEX_API_KEY     # 密钥只放环境变量，启动时读取，缺失时拒绝启动
    sandbox: workspace-write       # read-only | workspace-write
    network: false                 # Codex 里执行的命令能否联网
    turn_timeout_secs: 1800
    max_concurrency: 4             # 这个岗位同时最多几个 Codex 进程
    price: { input: 0, cached_input: 0, output: 0 }   # 美元 / 百万 token，用来记账和执行 budget_per_day_usd；也可以写 cache_write：codex-cli 0.169.0 的用量里有缓存写入（`cache_write_input_tokens`），按它计价
```

配置校验：

- `engines` 里的岗位必须存在。
- 用引擎的岗位设了 `budget_per_day_usd`，就必须写 `price`。
- 这个岗位的员工不能 `tools: false`，因为引擎需要工作目录。
- 用引擎的岗位不调 `model` 里的模型，所以不检查它的端点。字段本身仍要写，因为岗位定义要求有。

### D-22 每轮起一个进程 · 已实现（#22）

- 每轮跑一次 `codex exec --json`，跑完进程就退出。空闲员工不占进程，“每个空闲员工只占几 KB”这一点不变。
- 第一轮：从标准输入传入系统提示词、分隔线，再加对话里的新消息（Q-05）。
- 之后几轮：参数末尾加 `resume <Codex 会话 id>`，标准输入只传上一轮之后的新消息，比如人的追问、任务说明、任务结果、卡片选定结果。
- 每次调用的参数：
  - `exec --json --skip-git-repo-check`，工作目录不一定是 git 仓库
  - `--cd <workspace>`、`--sandbox <sandbox>`
  - `-c approval_policy="never"`（岗位写了 `codex.shell(…)` 先问人的规则时不用 `codex exec`，改走 `codex app-server`，见 D-67）
  - `-m <model>`（配置了模型时）
  - `-c mcp_servers.ip.url="<地址>"`、`-c mcp_servers.ip.bearer_token_env_var="IP_MCP_TOKEN"`（有 `/mcp` 时）
  - `-c sandbox_workspace_write.network_access=true`（`network` 为 true 时）
  - 最后是 `-`，表示从标准输入读提示词
- MCP 地址用本机回环地址加服务监听的端口：`http://127.0.0.1:<端口>/mcp`。由 `ip serve` 开始监听后设置（`Runtime::set_mcp_url`）。
- 本轮令牌的期限是 `turn_timeout_secs` 加 60 秒；这一轮结束时调 `end_turn`。
- 环境变量全部清空，只给 `PATH`、`HOME`、`CODEX_HOME`、`CODEX_API_KEY`、`IP_MCP_TOKEN`。
- 和提议的不同：`CODEX_HOME` 指向 `data_dir/engines/<员工 id>/codex`，`HOME` 指向 `data_dir/engines/<员工 id>`，都不在工作目录（`data_dir/workspaces/<员工 id>`）里。这样 Codex 在自己的沙箱里改不到自己的配置和会话记录。每个员工互相隔离，也不读宿主机的 `~/.codex`。
- 进程放在单独的进程组里，超时就整组终止，和 `ip-tools` 处理 shell 超时一样。
- `turn_timeout_secs` 从排队等空位就开始算（`max_concurrency` 用满时要排队），否则本轮令牌可能在 Codex 还没开始时就过期。
- 提示词在单独的任务里写进标准输入：提示词超过管道缓冲、而进程又不读时，不会卡在超时保护之外。
- 参数顺序（`exec` 的选项放在 `resume` 之前）和 JSONL 格式，原来是按 2026-11 的资料写的。2026-11-14 用真实 Codex（`codex-cli 0.169.0`）验收（M2-6）时核对过：参数顺序可用，输出解析改了四处（给组织工具的 MCP 服务器加 `default_tools_approval_mode="approve"`；中途的顶层 `error` 事件只当警告，成败看 `turn.failed` 和 `turn.completed`；空的 `"error": null` 不算出错；`cache_write_input_tokens` 计入用量）。见 `docs/ip/acceptance-2026-11-14-codex.md`。只在这一个版本上跑过。

### D-23 引擎会话表 · 已实现（#22）；累计用量四列是提议（v0.20，等工程师审查）

```sql
CREATE TABLE IF NOT EXISTS engine_sessions (
    agent_id      TEXT NOT NULL,
    thread_id     TEXT NOT NULL,
    engine        TEXT NOT NULL,   -- codex
    session_id    TEXT NOT NULL,   -- Codex 的会话 id（thread.started 事件里给出），resume 时用
    last_message  TEXT NOT NULL,   -- 已交给引擎的最后一条消息；下一轮从它之后取新消息
    updated_at_ms INTEGER NOT NULL,
    -- 这个会话到上一轮为止累计报告的用量（v0.20）
    used_prompt_tokens      INTEGER NOT NULL DEFAULT 0,
    used_cached_tokens      INTEGER NOT NULL DEFAULT 0,
    used_cache_write_tokens INTEGER NOT NULL DEFAULT 0,
    used_completion_tokens  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (agent_id, thread_id)
) WITHOUT ROWID;
```

- 这张表是运行状态，不写事件日志：每轮都会更新，写进日志只会让日志膨胀。
- `last_message` 只在一轮成功后前移，并且取这一轮开始时对话里的最后一条消息。所以这一轮进行中新来的消息不会被跳过，失败的一轮下次会重新交一遍。
- 岗位换了引擎种类时，旧会话不再续接，从头开始。
- 累计用量（v0.20，backlog E-10）：`codex exec resume` 的 `turn.completed` 报的是整个会话的累计用量，不是这一轮的。运行时把已存的累计值经 `TurnContext::session_usage` 交给引擎，引擎报回这一轮的差值（`usage`、`cost_usd`，记账用）和新的累计值（`session_usage`，存回这张表）。
  - `codex exec` 和 `app-server` 都只比较实际报出的计数器。同一轮收到多份累计快照时，每项取最后一次报出的数。没报的项沿用上次累计值，本轮该项记 0。例如上一轮报了缓存写入量、这一轮没报，不会把以前的输入输出再记一遍。
  - 实际报出的项都不小于已存的累计值时，只记差额。有一项明确变小（包括报出 0）时仍按本轮用量全额记，累计值往上加，此时缺项也只加 0。
  - Codex 另开了会话（`thread.started` 给的 id 和续接的不一样）时，基线是 0。
  - 失败的一轮不前移 `last_message`，但累计用量照存，否则下一轮会把这一轮已经记过的用量再记一次。
  - 旧库打开时自动补上这四列，默认 0；旧会话的下一轮会按全量记一次（多记这一次），之后正常。

### D-24 Codex 输出怎么记进对话 · 已实现（#22）

逐行解析 JSONL 输出，按下表处理：

| Codex 事件 | 怎么处理 |
| --- | --- |
| `thread.started` | 记下会话 id，这一轮成功后写入 `engine_sessions` |
| `item.completed`，类型 `agent_message` | 写成 `Body::Text` |
| `item.completed`，类型 `command_execution` | 写成工具调用 `codex.shell`（命令）和工具结果。退出码为 0 才算成功；输出截断到 16 KB，失败时附上退出码 |
| `item.completed`，类型 `file_change` | 写成工具调用 `codex.edit`，结果写改动清单（每行“类型 路径”） |
| `item.completed`，类型 `mcp_tool_call` | 写成工具调用 `mcp__<服务器>__<工具>` 和工具结果 |
| `item.completed`，类型 `reasoning` | 不记 |
| `turn.completed` | 按 `usage`（输入、缓存命中输入、缓存写入 `cache_write_input_tokens`、输出）和 `price` 折算费用，计入岗位预算 |
| `turn.failed`、`error` | 本轮失败，照旧走“这轮失败”和“任务受阻” |
| 进程超时 | 整组终止，本轮失败 |
| 退出码非 0、又没有 `turn.completed` | 本轮失败，原因里附上 stderr 末尾 4 KB |
| 不认识的事件、不是 JSON 的行 | 打调试日志后忽略 |

步数等于工具调用数加回复条数。第一版不发逐字的 Delta 事件。

### D-25 预算 · 已实现（#22）

- 每轮开始前检查预算，用满了就不启动这一轮。
- 一轮进行中拿不到用量，所以最多超出一轮的费用。用 `turn_timeout_secs` 兜底（Q-06）。
- 失败的一轮也按报告的用量记账。

### Codex 引擎测试

已实现（#22）：

- **单元测试**（`ip-engines/src/codex.rs`）：配置默认值，不允许的沙箱级别和拼错的字段被拒绝；首轮和续接时的命令行参数；各类 JSONL 事件和条目的解析。
- **端到端测试**（`ip-server/src/engine_tests.rs`）：用 bash 写的假 `codex`，记录每次调用的参数、标准输入、环境变量和工作目录，再按场景输出录好的 JSONL。
  - 第一轮带系统提示词新开会话，第二轮用 `resume sess-1`，标准输入只有新消息。
  - 输出按 D-24 记进对话，作者都是这位员工。
  - `CODEX_HOME`、`HOME` 在 `data_dir/engines/<员工 id>`，工作目录是员工的工作目录，环境里有本轮令牌。
  - 用量按价格计费，计入岗位当天的花费。
  - 超时 1 秒立即整组终止，不等脚本里的 `sleep 30`；派给它的任务标为受阻，派活对话收到任务回报，执行对话里有“这轮失败”。
  - 异常退出时，失败原因带上 stderr。
  - 假 codex 用 curl 调 `/mcp` 的 `update_task` 交回任务：任务完成，结果回到派活的对话。
  - `engines` 配置的解析和各项校验。


### D-36 Claude Code 引擎 · 已实现（backlog E-6）

和 Codex 一样套 D-20 的 `Engine` 接口，每轮起一个进程，跑完就退出。排队、超时整组终止、收 stderr 这些和 Codex 共用一份（`ip-engines/src/process.rs`），只是参数和输出格式不同。参数和输出格式按 Claude Code 2.1.330 写成，用它连假的模型接口核对过（见本节最后）；换版本时要重新核对。

```yaml
engines:
  ops-tester:
    kind: claude_code
    command: claude                # 可执行文件，默认 claude
    model: <模型名>                # 传给 --model；省略时用 Claude Code 的默认模型
    api_key_env: ANTHROPIC_API_KEY # 用 API key 时必填：--bare 只认 API key，不读登录状态和钥匙串；用订阅见 D-64
    # base_url: https://...        # 兼容 Anthropic 接口的网关，以 ANTHROPIC_BASE_URL 交给 Claude Code
    access: workspace-write        # read-only | workspace-write
    allowed_tools: ["Bash(cargo test:*)"]   # 预先放行的权限规则，原样交给 --allowedTools
    turn_timeout_secs: 1800
    max_concurrency: 4
    price: { input: 0, cached_input: 0, cache_write: 0, output: 0 }   # 美元 / 百万 token
```

配置校验：D-21 的几条照样适用。另外，`model` 和 `allowed_tools` 里的每一条不能为空、不能以 `-` 开头、不能含控制字符，否则会被当成别的参数；`base_url` 要以 `https://` 或 `http://` 开头。

**每轮的参数**

- `-p --bare --restricted --output-format stream-json --verbose`。
  - `--bare`：不读 CLAUDE.md、钩子、插件、自动记忆，认证只认 `ANTHROPIC_API_KEY`。
  - `--restricted`：不读用户、项目、本地的设置文件，文件工具只能动工作目录，Bash 要在 `--tools` 里点名才有。
- `--permission-mode acceptEdits --permission-prompts none`：工作目录里的改动自动接受；要人批准的一律拒绝，因为没有人能回答。岗位在 `action_approvals` 里配了规则时（D-67），`--permission-prompts none` 换成 `--permission-prompt-tool mcp__ip__approve_action`，对上规则的发卡片问人。
- `--tools Bash,Edit,Read`，`access: read-only` 时只有 `Read`。`--bare` 下内置工具只有这三个，`--tools` 写别的也不会有。
- `--strict-mcp-config`：不读工作目录里的 `.mcp.json`。有 `/mcp` 时再加：
  - `--mcp-config '{"mcpServers":{"ip":{"type":"http","url":"<地址>","headers":{"Authorization":"Bearer ${IP_MCP_TOKEN}"}}}}'`。令牌不写进参数（`ps` 看得到），由 Claude Code 从环境变量展开。
  - `--allowedTools mcp__ip`：组织工具已经由本轮令牌限定范围，一律放行。
- `allowed_tools` 里的每一条：`--allowedTools <规则>`。
- `--append-system-prompt-file <data_dir>/engines/<员工 id>/prompts/<对话 id>.md`：每轮把系统提示词写进这个文件，一轮结束后删掉。续接时也给，因为 Claude Code 记下第一轮的提示词后会沿用，压缩上下文后才重新生成。
- `--model <model>`（配置了时）。
- 之后几轮：`--resume <会话 id>`，会话 id 取自 `system`/`init` 事件。

和 Codex 不同，系统提示词不进标准输入，标准输入里只有上一轮之后的新消息，第一轮也一样。

环境变量全部清空，只给这几个：

- `PATH`。
- `HOME`：`data_dir/engines/<员工 id>`。
- `CLAUDE_CONFIG_DIR`：`HOME` 下面的 `claude`，会话记录也在里面。
- `ANTHROPIC_API_KEY`，以及配了时的 `ANTHROPIC_BASE_URL`。
- `IP_MCP_TOKEN`。
- `DISABLE_AUTOUPDATER=1`、`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`：不自动升级，不发遥测和错误报告。

**输出怎么记进对话**

| stream-json 事件 | 怎么处理 |
| --- | --- |
| `system`，subtype `init` | 记下 `session_id`。`mcp_servers` 里没连上的记成警告，这一轮没正常结束时附在失败原因里 |
| `assistant` 的 `text` 块 | 写成 `Body::Text` |
| `assistant` 的 `tool_use` 块 | 写成工具调用。内置工具记成 `claude.<工具>`（如 `claude.Bash`），MCP 工具照原名 `mcp__ip__<工具>` |
| `user` 的 `tool_result` 块 | 写成工具结果，`is_error` 为真算失败，输出截断到 16 KB。被拒绝的调用也在这里，原因写在结果里 |
| `thinking` 块 | 不记 |
| 带 `parent_tool_use_id` 的消息（子智能体内部） | 不记 |
| `result` | 用量按 `usage` 和 `price` 折算，全部输入是 `input_tokens` 加上 `cache_read_input_tokens` 和 `cache_creation_input_tokens`。`is_error` 为真或 subtype 以 `error` 开头就是失败：原因取 `result`，没有就取 subtype；非零退出时附上 stderr 最后一行 |
| 没有 `result`，以及超时 | 和 Codex 一样（D-24） |

不用 `total_cost_usd` 记账：续接时它是整个会话的累计，每轮都记会重复。`usage` 只算这一次进程，直接计费；引擎会话表里的累计用量（D-23）在上一轮的基础上加上它。Codex 续接时报的用量本身就是累计值，那边按上一轮存下的累计值做差（backlog E-10）。

**能做什么**

Claude Code 没有 Codex 那样的系统沙箱，能做什么全靠它的权限规则：

- 工作目录外的读写、没放行的命令都会被拒绝。核对过 `touch /tmp/…`、`python3 -c …`、读 `/etc/hostname` 三种。
- Claude Code 认为安全的简单命令（如 `echo hi > a.txt && cat a.txt`）在 `acceptEdits` 下自动放行。
- `allowed_tools` 放行的命令不受工作目录限制，还能执行工作目录里的代码。比如 `Bash(cargo test:*)` 会跑项目里的测试代码，等于放行了这个项目能做的任何事。只在可信的项目上放行；要隔离，就把 ip 跑在容器里（`docs/ip/deploy-docker.md`）。
- Claude Code 自带的沙箱（Linux 上用 bubblewrap）第一版不用：要另外装，云主机上也没验过。
- 和 Codex 一样，不带 harness 的代理变量，只能经代理出网的主机上连不上 Anthropic。
- 续接时找不到会话（比如删了 `data_dir/engines`），这个对话之后每轮都会失败，原因写在“这轮失败”里。Codex 也一样。

**怎么核对的（2026-11-21）**

用本机的 Claude Code 2.1.330，连一个假的 Anthropic 消息接口（本机的 Python 脚本，按触发词回固定内容，不调真模型）：

- 单独跑 `claude`，核对了这些：
  - 上面的参数都能用，`${IP_MCP_TOKEN}` 会被展开，`--append-system-prompt-file` 生效；
  - 工作目录里 `.claude/settings.json` 写的钩子和放行规则都不生效；
  - 越界的命令和读取被拒绝；
  - 接口报错、续接时找不到会话时的输出；
  - 续接时 `usage` 和 `total_cost_usd` 的差别。
- 再用 `ip serve` 配 `claude_code` 引擎，从 `/ws` 操作：
  - 派任务后，员工经 `/mcp` 的 `update_task` 交回了任务。这一步是真的 Claude Code 作为 MCP 客户端连 ip 的 `/mcp`。
  - 新对话里跑了简单命令，也跑了放行的 `sh test.sh`。续接同一对话时，模型收到了前几轮的消息。
  - 没放行的命令被拒绝。

没用真的 Claude 模型跑过，也没在真实项目上跑过。

**测试**

- 单元测试（`ip-engines/src/claude_code.rs`）：配置默认值和校验；首轮、续接、只读时的参数；stream-json 各类事件的解析，样例取自 2.1.330 的真实输出。
- 端到端测试（`ip-server/src/engine_tests.rs`，和 Codex 共用假引擎脚本）：
  - 首轮和续接的参数、标准输入、提示词文件、环境变量、工作目录；
  - 输出记进对话；
  - 按价格计费，不按累计的 `total_cost_usd`；
  - 接口报错、缺少 `result`、找不到会话三种失败的原因；
  - 照 `--mcp-config` 用 curl 调 `/mcp` 的 `update_task` 交回任务。

### D-64 用部署主人自己的订阅跑引擎 · 提议（backlog E-17）

背景：维护者 2026-12-08 提出，让人把自己的 Claude、ChatGPT 订阅接进来，员工调官方 CLI 时用这份订阅，完全按官方规则来。当天定第一版只做“部署主人”一个人（I.P. 还没有账号体系）。

**官方规则（2026-12-08 核对）**

- Anthropic（[Legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)、[Authentication](https://code.claude.com/docs/en/authentication)）：允许终端用户用自己的订阅登录未修改的 Claude Code，平台托管 Claude Code 的情形也在内；每个终端用户用自己的凭据，用量记在自己名下。不允许第三方在自己的应用里提供 Claude.ai 登录、代表用户经订阅凭据转发请求、收集、存储或中转 Claude.ai 凭据和会话令牌（登录必须走 Anthropic 自己的流程）、替用户付费或转售、改 Claude Code 或去掉它的登录方式。在自己的产品或服务里预装、运行 Claude Code（比如托管给客户）要先同意 Anthropic 的商业条款。订阅额度按普通的个人使用设计。
- OpenAI（[Codex Authentication](https://learn.chatgpt.com/codex/auth)、[Terms of Use](https://openai.com/policies/row-terms-of-use/)）：Codex 支持用 ChatGPT 登录，没浏览器的机器用设备码登录（`codex login --device-auth`，要先在 ChatGPT 安全设置里打开）；凭据由 Codex 存在 `CODEX_HOME`；不要分享 `auth.json`；自动化推荐 API key；条款不许分享账号或让别人用你的账号。“第三方平台替用户托管 Codex”文档没有写明，对外托管前先问 OpenAI。

由此定的几条：

1. 只调官方原版 CLI，不改、不包装它的登录。
2. 登录、查状态、登出都由 CLI 自己完成，ip 不经手、不读取、不存储任何凭据或令牌；不支持粘贴 `claude setup-token` 的令牌或上传 `auth.json`。
3. 订阅只为它的主人工作。
4. ip 不替人付费、不转售。

**配置**

```yaml
subscriptions:
  owner_ids: ["slack:U012ABCDEF"]   # 主人在外部渠道里的身份；控制台的人一律算主人
engines:
  ops-tester:
    kind: claude_code               # 或 codex
    auth: subscription              # 默认 api_key
    # max_concurrency: 1            # 用订阅时省略是 1，最多 2
```

- `auth: subscription` 时不能写 `api_key_env`、`price`，Claude Code 不能写 `base_url`，岗位不能设 `budget_per_day_usd`（订阅不按 token 计价，花费记 0，用量照记）。`max_concurrency` 省略时是 1，最多 2。
- `auth: api_key`（默认）时和以前一样；Claude Code 仍要写 `api_key_env`。
- `owner_ids` 每一项写成 `<渠道>:<用户 id>`，渠道要在 `channels` 里。

**登录**

- `ip subscription login|status|logout <claude-code|codex> --config ip.yaml`，在主机终端里运行。只做一件事：建好 `<data_dir>/subscriptions/<种类>`（权限 0700），把终端交给官方命令，退出码照传。去掉 `ANTHROPIC_API_KEY`、`ANTHROPIC_AUTH_TOKEN`、`ANTHROPIC_BASE_URL`、`CLAUDE_CODE_OAUTH_TOKEN`、`CODEX_API_KEY`、`OPENAI_API_KEY` 等会挡住订阅的变量。
  - Claude Code：`CLAUDE_CONFIG_DIR=<目录> claude auth login --claudeai`、`claude auth status --text`、`claude auth logout`。
  - Codex：`CODEX_HOME=<目录> codex login --device-auth`、`codex login status`、`codex logout`。目录里写一份 `config.toml`：`cli_auth_credentials_store = "file"`，因为引擎进程的环境变量是清空的，连不上系统钥匙串。人改过的不覆盖。
- `ip check` 对用订阅的引擎多跑一次查状态命令，只看退出码，不读也不打印输出。
- 第一版不在控制台里登录。以后要做，也只能显示官方 CLI 给的链接和设备码，不能让人把授权码或令牌交给 ip。

**运行**

- Claude Code：不加 `--bare`（它只认 API key），`--restricted` 照样不读用户、项目、本地的设置文件；另给 `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1`、`CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`。`CLAUDE_CONFIG_DIR` 指向订阅目录，不给 `ANTHROPIC_API_KEY`。其余参数和 D-36 一样。
- Codex：`CODEX_HOME` 指向订阅目录，不给 `CODEX_API_KEY`。`HOME` 仍按员工分开。
- 同一种 CLI 默认共用订阅目录，配置了命令审批的 Codex 按岗位单独登录（见 D-67）。会话记录也在相应的目录里，按会话 id 续接。引擎会话表里的种类记成 `claude_code:subscription`、`codex:subscription`（`Engine::session_kind`），换了登录方式旧会话不再续接；给前端看的 `engine_kind` 不变。
- 只为主人工作：引擎接口加 `Engine::owners()`，用订阅时返回 `owner_ids`。运行时每一轮开始前查这个对话，以及顺着任务的 `origin_thread_id` 往上（最多 16 层）的派活对话：人写的消息都得是主人写的，控制台的人一律算主人，外部渠道的人要在 `owner_ids` 里；员工和系统（定时任务）写的不算。有别人时这一轮直接失败，不起进程，原因写“这位员工用的是部署主人的订阅，按官方规定只能为主人本人工作；这件事有 <名字> 参与……”。不自动退回 API key，免得悄悄花钱。每个对话只看最近 `history_limit` 条。
- 一轮失败、原因里有登录、鉴权、额度用完一类的字样时，附上“在主机上运行 `ip subscription status …` 查看，`ip subscription login …` 重新登录”。

**还没做、要注意的**

- 控制台配对的设备一律算主人：给别人配对设备，等于让他用主人的订阅。用订阅时只给自己的设备配对。
- 对外托管（给客户部署）：每个客户在自己的部署里用自己的订阅登录，运营方不替客户登录、不代付；运营方要先同意 Anthropic 商业条款，Codex 订阅用于托管前先问 OpenAI，否则客户改用自己的 API key。不用 Claude Code、Anthropic 的名字和标志做产品名，只能如实写“运行 Claude Code”。
- 多账号（每个人接自己的订阅）要先有账号体系，不在这一步。
- 不加 `ip bench`：每轮只多查几次存储，和模型调用比可以忽略。
- 测试：`ip-engines` 单元测试测配置校验、登录命令和环境变量、订阅目录权限、报错提示；`ip-server` 的 `subscription_engines_serve_only_the_owner` 用假 `claude` 测订阅模式的参数和环境变量、控制台和主人的 Slack 身份能跑、别人发起的和派活链上游有别人的直接失败、没登录时的提示。都用假 CLI。`ip subscription status claude-code` 和 `ip check` 在本机 Claude Code 2.1.339 上跑过（没登录，退出码 1、报“没登录”）。没用真的订阅登录跑过一轮，Codex 的登录命令没在真 Codex 上跑过。

### D-65 Google Antigravity 引擎，经 ACP 用部署主人的订阅 · 提议（backlog E-18）

背景：维护者 2026-12-08 提出，把 Google Antigravity 的订阅也接进来，按官方对 ACP 的要求来。范围和 D-64 一样，只做部署主人。

**官方规则（2026-12-08 核对）**

- [Antigravity 附加条款](https://antigravity.google/terms)第 6 条：允许“经支持的接口运行未修改的 Antigravity harness”，包括用第三方界面经 Agent Client Protocol 包装它、从别的 harness 把它当工具或子智能体调、用 CLI 的无界面模式；不允许把 Antigravity 的额度或凭据（如 OAuth 令牌）直接用在官方运行时之外的第三方软件里，不允许改动或绕过运行时、把 harness 改成裸的模型代理给外部的智能体循环用，不允许在多人之间共用、合用或转售个人额度。违反的后果是暂停 Antigravity 使用权，可以申诉。[FAQ](https://antigravity.google/docs/faq) 写法相同。
- [ACP 文档](https://antigravity.google/docs/ide/extensions/acp/)：`agy acp` 是官方自带的 ACP 服务端，经标准输入输出说 JSON-RPC，协议版本 1；用交互式 `agy` 存下的凭据，没登录时回 `Authentication required`（-32000）；`--sandbox`、`--disable-telemetry`、`--process-per-session`（编辑器配 HTTP MCP 服务器时要）等参数放在 `acp` 后面。
- [登录文档](https://antigravity.google/docs/install)：凭据存在系统钥匙串（Linux 是 Secret Service/dbus）；远程机器上打开链接、在自己的浏览器里登录、把授权码贴回来；没有单独的登录、登出命令，登出是交互式 `agy` 里的 `/logout`；设置在 `~/.gemini/antigravity-cli/settings.json`。

由此定的：ip 只当 ACP 客户端（相当于编辑器），`agy` 用它自己的智能体循环、模型和工具干活；ip 不碰它的令牌，不把它当模型接口用；订阅只为主人工作（D-64 的规则照用）。

**配置**

```yaml
engines:
  researcher:
    kind: antigravity
    auth: subscription        # 必填，第一版只支持订阅
    # command: agy
    # access: workspace-write # read-only | workspace-write
    # network: false          # 是否放行联网抓取（fetch）
    # turn_timeout_secs: 1800
    # max_concurrency: 1      # 最多 2
```

没有 `model`、`api_key_env`、`price`（`deny_unknown_fields`）。模型用账号在 Antigravity 里的默认设置。

**登录**

- `ip subscription login antigravity`：`HOME=<data_dir>/subscriptions/antigravity` 打开交互式 `agy`，它第一次打开时自己走登录；登好后退出。`logout` 一样打开 `agy`，在里面输入 `/logout`。去掉 `GEMINI_API_KEY`、`GOOGLE_GEMINI_BASE_URL`、`AGY_ADC_AUTH`，免得它改用 API key 或 ADC。
- `ip subscription status antigravity` 和 `ip check`：`agy` 没有查状态的命令，起 `agy acp`，`initialize` 后在临时目录里 `session/new`，回 -32000 就是没登录。不调模型。

**每轮**

- 起 `agy acp --sandbox --disable-telemetry`，有 `/mcp` 时加 `--process-per-session`。工作目录是员工的工作目录。环境变量清空，只给 `PATH`、`HOME`（订阅目录）、`TMPDIR`（`data_dir/engines/<员工 id>`）和有的话 `DBUS_SESSION_BUS_ADDRESS`、`XDG_RUNTIME_DIR`、`LANG`（钥匙串要用）。
- `initialize`：协议版本 1，不声明文件和终端能力（`agy` 用自己的工具），回来的版本不是 1 就失败。
- 第一轮 `session/new {cwd, mcpServers}`；之后有 `sessionCapabilities.resume` 用 `session/resume`，否则有 `loadSession` 用 `session/load`（重放的历史不记），都没有就失败。组织工具是一项 HTTP MCP 服务器：`{type: "http", name: "ip", url, headers: [{name: "Authorization", value: "Bearer <本轮令牌>"}]}`，令牌经标准输入传、不进参数；`agy` 不支持 HTTP MCP 时照样跑、记一条警告。
- `session/prompt`：第一轮是“系统提示词、分隔线、新消息”，之后只有新消息。`stopReason` 是 `end_turn` 算成功，其余算失败并写明原因。
- `session/update`：回复片段拼起来，遇到工具调用或一轮结束时写成一条 `Body::Text`；`tool_call` 写成工具调用 `antigravity.<种类>`（输入是标题和 `rawInput`）；状态到 `completed` / `failed` 时写工具结果（内容的文字，没有就用 `rawOutput`，截断到 16 KB）；思考、计划、用量等不记。
- `session/request_permission`：先按下面的规则答。岗位在 `action_approvals` 里配了规则时，放行的操作再比对一遍规则，对上的发卡片等人选（D-67，2026-12-13 起）。涉及的路径（相对路径按工作目录算，去掉 `..`，已存在的按真实路径）都得在工作目录里；读、搜索、思考放行；改、删、移动要 `workspace-write` 且要说明路径；执行要 `workspace-write`（命令在 `agy --sandbox` 的终端沙箱里）；联网抓取要 `network: true`；切模式和其他一律拒绝。放行只选“允许一次”，拒绝选“拒绝一次”，没有合适的选项回 `cancelled`。`agy` 反过来要文件、终端能力时回“方法不存在”。
- 记账：订阅不按 token 计价，花费记 0，用量不记（ACP 的 `usage_update` 是上下文占用，不是计费用量）。会话种类记成 `antigravity:subscription`。
- 超时、叫停整组终止进程（和 D-22 一样）。没登录时附上 `ip subscription login antigravity` 的提示。

**还没做、要注意的**

- 已在 Windows 用真实 `agy` 1.6.6 验证 ACP 命令审批，环境和限制见[验收记录](acceptance-2026-12-30-engine-approvals.md)。真实会话续接、组织工具回调与无 Secret Service 的 Linux 登录仍待验证。
- 对外托管：条款第 6 条禁止多人共用个人额度；给客户部署时每个客户在自己的部署里用自己的 Google 账号登录。条款里没有写托管给别人用的情形，商用前先问 Google。
- 不加 `ip bench`：每轮多起一个进程，和模型调用比可以忽略。
- 测试：`ip-engines` 单元测试测配置、参数、权限规则、选项挑选、ACP 能力解析；`ip-server` 的 `antigravity_turns_go_through_acp` 用一个说 ACP 的假 `agy`（Python 脚本）测首轮、续接、权限答复、记进对话、令牌不进参数、没登录和登录状态检查。

### D-66 换执行方时的交接摘要 · 提议（backlog E-19，[#210](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/210)）

**问题**：引擎靠自己的会话记住之前的内容，会话按种类存（D-23，`session_kind`）。岗位换了引擎或登录方式，旧会话不续接，新引擎开新会话；两轮引擎之间有内置循环替员工做过事（岗位先不配引擎、后来配上），引擎续接的会话里没有那几轮。原来这两种情况引擎都只拿到人写的消息，员工之前的回复、工具调用、计划、改过的文件和测试结果都丢了。

**做法**：在 `engine_turn` 里，取新消息的同时挑出“引擎没见过的员工自己的消息”：

- 没有能续接的会话时：这段历史里员工写的全部消息，加上压缩摘要（`Body::Summary`）。
- 有会话时：会话上次保存（`updated_at_ms`）之后员工写的消息。引擎自己上一轮写回的消息都早于这个时刻（会话在那一轮结束后才保存），所以挑出来的是别的执行方写的。不加列、不改表。

有这样的消息时，在交给引擎的输入最前面（团队上下文的开头之后）放一份交接摘要（`ip-runtime/src/handoff.rs`），按对话记录和计划表整理，不调模型、不读工作目录：

- 一句说明：之前有一部分是别的执行方以你的名义做的，对话记录里“员工 <id>”的消息就是你之前的回复，接着做、不要从头再来。
- 更早的压缩摘要（最多 2000 字）。
- 这个对话现在的计划（`plans` 表，D-45）：每步的状态、要人拍板的步骤、说明。
- 改过的文件：按工具名认出改文件的调用（内置的 `write_file`、`edit_file`；`codex.edit`；`claude.Edit`、`claude.Write`、`claude.MultiEdit`、`claude.NotebookEdit`；`antigravity.edit|delete|move`；名字里去掉 `引擎.` 前缀后比），取参数里几层以内的 `path`、`file_path`、`notebook_path`，按最后一次改的先后，最多 30 个。
- 测试和检查：shell 类调用（`shell`、`codex.shell`、`claude.Bash`、`antigravity.execute`）里像测试、检查、构建的命令（含 `test`、`pytest`、`clippy`、`lint`、`check`、`build`、`tsc` 等词），每条命令只留最后一次的结果；失败的附上输出最后 400 字，没有结果的标出来。最多 6 条。
- 最近的工具步骤：最多 12 步，每步“工具名：命令或路径或参数（最多 160 字）→ 成功、失败或没有结果”。
- 整份最多 6000 字，多的截掉。

员工之前的文字回复不放进摘要，而是和人写的消息一起按原来的先后放进对话记录（`TurnContext::input` 的写法不变），这样问答的顺序不丢。

**不在这条里的**：

- 反方向（引擎 → 内置循环）：引擎经 `TurnSink` 写回的回复、工具调用和结果存在对话里，内置循环每轮读整段历史（最近 `history_limit` 条，有压缩摘要时从摘要开始），本来就看得到，不用另外交接。
- 推理过程：`ip-engines` 本来就不把引擎的思考过程记进对话，交接不了。
- 引擎一轮失败、用量也没变时不更新会话，这一轮已经写回的消息下次会被当成“没见过的”交一遍；多交一点，不影响结果。

**接口**：`TurnContext::input` 的说明补一句（引擎没见过员工之前做的事时前面有交接摘要），类型不变。

**性能**：只在换执行方后的第一轮整理一次，是对内存里已取出历史的一遍扫描，不算热路径，不加 `ip bench`。每轮多出的只是按时刻过滤一遍消息。

**测试**：`handoff.rs` 的单元测试测各引擎工具名的文件和命令认法、同一命令只留最后一次、失败输出取尾、压缩摘要、上限；`handoff_tests.rs` 用假引擎测换了引擎、中间有内置循环做过事时都交接（摘要在前、员工之前的回复在人的新消息之前），续接自己的会话和第一轮都不交。只用假引擎测过，没在真的 Codex、Claude Code、Antigravity 之间换过。
### D-73 外部引擎的外层沙箱、macOS 的 Seatbelt 沙箱、Claude Code 自带的沙箱 · 提议（backlog E-23）

背景：维护者 2026-12-09 要求给外部引擎和 Mac 加沙箱。之前（Q-04、D-22、D-36）外部引擎只靠它们自己的沙箱，那只管它们执行的命令；引擎进程本身（读文件、改文件的工具）跑在服务的权限下，能读别的员工的工作目录、数据目录、本机 PostgreSQL 的套接字和用户目录里的凭据。macOS 没有 bubblewrap，`ip local init` 写 `sandbox.mode: none`，员工的 shell 命令不隔离。Claude Code 自带的沙箱一直没开。D-73 的编号空出 D-66 到 D-72 给同时在做的几件事。

**配置**

```yaml
sandbox:
  mode: bubblewrap        # bubblewrap | seatbelt | none；seatbelt 只在 macOS 上有
  network: false
  engines: true           # 外部引擎进程包外层，只在 mode: bubblewrap 时生效；默认 true
  engine_read_paths: []   # 外层里额外只读可见的路径（引擎装在被藏起来的目录里、自动找不全时）
engines:
  ops-tester:
    kind: claude_code
    sandbox: true         # 打开 Claude Code 自带的沙箱，默认 true
    allowed_domains: []   # 沙箱里的命令能连的域名，如 crates.io、*.npmjs.org
```

**Linux：外部引擎包一层 bubblewrap**（`ip_tools::EngineJail`）

- 每轮的引擎进程（Codex、Claude Code、Antigravity）都这样起：`bwrap --ro-bind / / --proc /proc --dev /dev --tmpfs /tmp`，再把要藏的目录换成空的 tmpfs（要藏的文件换成 `/dev/null`），再把引擎的安装目录只读挂回来，再把这一轮要写的目录可写挂回来（路径和宿主机上一样，命令行参数不用改），`--chdir <工作目录> --unshare-all --share-net --die-with-parent --new-session -- <引擎> <参数>`。环境变量照旧只给 D-22、D-36、D-65 说的那几个，由 bwrap 原样传进去。
- 藏起来的：服务的数据目录（别的员工的工作目录、引擎目录、订阅目录、`ip local` 的数据库文件）、服务的工作目录（常放着 `ip.yaml` 和 `.env`，是 `/` 或系统目录时不藏）、服务的 `HOME`、`/home`、`/root`、`/mnt`、`/media`、`/srv`、`/run/postgresql`、`/run/containerd`、Docker 的套接字。
- 可写的：员工的工作目录、`<data_dir>/engines/<员工 id>`，用订阅时加订阅目录（D-64）。别处只读，`/tmp` 是新的。
- 引擎的安装目录：在 PATH 里找到的可执行文件和它的真实路径所在的目录，目录叫 `bin` 时取上一级（npm、pip 装的程序代码在 `<前缀>/lib`）；再加上它 `#!` 行里解释器（如 `node`）的。系统目录本来就可见，不单独挂。找不全时写进 `engine_read_paths`。
- 保留网络：引擎要连模型接口和本服务的 `/mcp`。Codex 的 `network`、Claude Code 的 `allowed_domains` 管的是引擎执行的命令能不能联网，由引擎自己的沙箱管。
- 引擎自己的沙箱在外层里照常起，是第二层。启动时和 `ip check` 试一次在外层里再起 bwrap；起不来时（CI 的 Ubuntu 24.04 runner 上就起不来：`No permissions to create a new namespace`，推测是 Ubuntu 给 bwrap 的 AppArmor 规则不许沙箱里再建用户命名空间，没核实）不包外层、告警：引擎自己的沙箱管的是它执行的命令，比外层要紧，外层里起不来它，Codex、Claude Code 的命令就全都跑不了。
- 外层起不来时 `ip serve` 不拒绝启动，记一条错误、引擎进程不包外层；`ip check` 报失败。这是后加的一层，不让升级前能跑的部署起不来。内置 shell 的沙箱仍然是起不来就拒绝启动。
- `ip check` 里引擎的 `--version` 也包在外层里跑，引擎装在被藏起来的目录里时能看出来。
- 主人登录订阅（`ip subscription login`）和 Antigravity 的登录探测不包外层：那是主人自己在主机上操作。

**macOS：不包外层，靠引擎自己的沙箱**

Seatbelt 不能嵌套：外层包了 `sandbox-exec`，Codex 的 `--sandbox`、Claude Code 的沙箱就都起不来。macOS 上三种引擎都有自己的 Seatbelt 沙箱（Codex 的 `--sandbox workspace-write`、Claude Code 的 `sandbox.enabled`、`agy --sandbox`），外部引擎靠它们。`mode: seatbelt` 时 `engines` 不起作用，`ip check` 报“要注意”。

**macOS：内置 shell 用 Seatbelt**（`Sandbox::Seatbelt`）

- `mode: seatbelt`：每条命令 `/usr/bin/sandbox-exec -p <规则> -D WORKSPACE=<工作目录> -D HIDDEN_0=<数据目录> /bin/sh -c <命令>`，路径用 `-D` 传参数、不拼进规则文本。规则先整体放行，再收紧：只能写工作目录、`/private/tmp` 和几个设备文件；读不到 `/Users`、`/Volumes`、`/private/var/root` 和数据目录里的文件内容（只挡内容，不挡元数据，否则工作目录上层的路径都解析不了），工作目录除外；不能执行 `open`、`osascript`，不能找 LaunchServices（免得拉起沙箱外的程序）；`network: false` 时断网。
- 比 bubblewrap 弱：没有新的命名空间，进程和别的系统目录照样看得到，`/tmp` 是共用的；不限资源（`sandbox.limits` 不生效，`ip check` 报“要注意”）。没有 pid 命名空间，超时时和 `mode: none` 一样整组杀进程。
- `ip local init`：有 bwrap 写 `bubblewrap`，没有 bwrap 而有 `/usr/bin/sandbox-exec`（macOS）写 `seatbelt`，都没有写 `none`。
- `sandbox-exec` 苹果标为不推荐使用，但 Codex、Claude Code 至今都靠它；苹果哪天去掉了，这里和它们一起换。

**Claude Code 自带的沙箱**

- `access: workspace-write` 且 `sandbox: true`（默认）时加 `--settings '{"sandbox":{"enabled":true,"autoAllowBashIfSandboxed":false,"allowUnsandboxedCommands":false,"network":{"allowedDomains":[...]}}}'`。`--bare`、`--restricted` 下 `--settings` 照样生效（帮助文本这么写；用本机 Claude Code 2.1.341 起过一次，`system/init` 里 `sandbox_enabled: true`）。
- `Bash` 执行的命令进沙箱：macOS 上是 Seatbelt，Linux 上是 bubblewrap 加 socat；只能写工作目录，只能连 `allowed_domains`。
- `autoAllowBashIfSandboxed: false`：放行规则不变，还是 Claude Code 认为安全的命令和 `allowed_tools`；不因为进了沙箱就放行所有命令。`allowUnsandboxedCommands: false`：命令不能要求跳出沙箱。
- Linux 上缺 bwrap 或 socat 时 Claude Code 不报错，照常不进沙箱地执行；`ip check` 对每个开着沙箱的 Claude Code 岗位查 PATH 里有没有这两个，没有报“要注意”。
- 打开以后，之前靠 `allowed_tools` 放行、要联网的命令（如 `Bash(cargo test:*)` 第一次下载依赖）会连不上，要把域名写进 `allowed_domains`，或写 `sandbox: false`。

**还没做、要注意的**

- 外层本身在 CI 的 Ubuntu 24.04 runner 上用真 bwrap 测过；那里外层里起不来 bwrap，所以那台机器上实际会退回不包外层。外层和引擎自己的沙箱嵌套能跑通的主机（如 Docker 里的 `apparmor=unconfined`）还没找到实测过，也没用真的 Codex、Claude Code、Antigravity 在外层里跑过一轮。开发容器里挂不了新的 `/proc`（保留网络时），外层的测试在那里跳过。
- 没在 Docker 容器里跑过外层。`deploy-docker.md` 要求的 `seccomp=unconfined`、`apparmor=unconfined`、`systempaths=unconfined` 应该够，要实测。镜像里没有 socat，Docker 里的 Claude Code 沙箱起不来，`ip check` 会提醒。
- Seatbelt 规则只在 CI 的 macOS runner 上跑过 `ip-tools` 的测试（写工作目录、读不到数据目录和 `/Users`、断网、不能 `open`），没在真的用户 Mac 上跟 `ip local` 一起跑过。
- 外层没有限资源（进程数、内存），靠 D-22 的超时和容器的上限。
- 不加 `ip bench`：每轮多做几次 `stat` 和拼参数，和起进程、调模型比可以忽略。
- 测试：`ip-tools` 测外层的参数顺序、`#!` 行解析、默认藏的目录，CI 里用真 bwrap 测能写工作目录和给了的目录、读不到数据目录里别人的文件、别处写不了、装在被藏起来的目录里的引擎能跑；Seatbelt 测规则的形状，macOS 的 CI 任务里用真 `sandbox-exec` 测；`ip-engines` 测 Claude Code 的 `--settings`；`ip-cli` 测 `ip local init` 在 macOS 上写 `seatbelt`。

---

### D-67 高危操作先问人：审批卡片 · 提议（backlog E-20）

背景：员工要做的操作原来只有两种结局：放行（内置工具、经 `/mcp` 的组织工具）或一律拒绝（Claude Code `--permission-prompts none`、Codex `approval_policy="never"`）。没有“停下来问人，人批准才做”。维护者 2026-12-09 要做高危操作的审批卡片。

- **配置**：ip.yaml 顶层 `action_approvals`：
  ```yaml
  action_approvals:
    timeout_secs: 900          # 等人选多久，到时按拒绝结掉；省略时 15 分钟，不能是 0
    roles:
      ops: ["shell(git push*)", "write_file(deploy/*)", "mcp__pay__*", "Bash(rm *)"]
  ```
  每条写成 `工具名` 或 `工具名(参数)`，两处都能用 `*` 通配，整串对上才算。括号里比对主要参数：`command`、`cmd`、`path`、`file_path`、`url` 里第一个有的，都没有时比对整串 JSON 参数。工具名用员工看到的名字（内置循环：`shell`、`write_file`、`mcp__<服务器>__<工具>`、`create_task` 等；Claude Code：`Bash`、`Edit` 等）。岗位不存在、括号不配对、工具名有空白、`timeout_secs: 0` 时启动拒绝；在线删岗位时还被这里指着也拒绝（整份校验）。不在 `Role` 里、不进协议，App 改岗位时不会把它丢掉。
- **新卡片类型** `ApprovalSubject::ActionApproval { agent_id, thread_id, tool }`（`action_approval`）。问题“<员工> 要执行 <工具>，批准吗？”，选项固定：0「批准」（执行这一次）、1「拒绝」（不执行）；没有推荐项；`reason` 写要做的操作、参数（最多 1500 字）和时限。
- **停下等人**：对上规则时，这一轮在执行这个操作前停住（模型端点的位置已经还掉，不占并发），发卡片，等人选：
  - 批准：照常执行，结果交给员工；
  - 拒绝：不执行，工具结果是“<人> 拒绝了这个操作，没有执行”，并提示员工不要换个写法再试同一件事，要么用 `ask_human` 问，要么换做法；
  - 超时：卡片按拒绝结掉（`by` 是“N 分钟没人选，自动拒绝”），员工收到“N 分钟内没人批准”。正好有人在那一刻选了的，以人选的为准。
  卡片和等着的一轮只在内存里配对（`Runtime::answer_action`）。那一轮已经不在了（被叫停、进程重启）时再选，`resolve_approval` 不叫员工，只在对话里记一句“<人> 对「<工具>」选了「…」，但等它的那一轮已经结束，这个操作没有执行”。启动时把上次进程留下的还没选的这类卡片按拒绝结掉（`by` 是“主机重启，那一轮已经结束”）。
- **管到哪里**：
  - 内置循环：每次工具调用（工作目录工具、组织工具、数据工具、MCP 工具）执行前；
  - 外部引擎经 `/mcp` 调组织工具和 MCP 工具时（Codex、Claude Code、Antigravity 都一样）；
  - Antigravity 自己的操作（2026-12-13，backlog E-20）：`session/request_permission` 先按 D-65 的权限规则答，规则拒绝的照旧拒绝、不问人；规则放行的，工具名记成 `antigravity.<ACP 的 kind>`（`antigravity.execute`、`antigravity.edit`、`antigravity.fetch` 等，和记进对话的名字一样）再比对 `action_approvals`。参数取自工具调用的 `rawInput`。对 `execute` 请求，已有 `command` 或 `cmd` 时沿用原字段，否则把 `CommandLine` 字符串作为审批命令。它没有 `command`、`path` 这类主要参数时补上第一个涉及的路径（工作目录里的写成相对路径），所以 `antigravity.execute(git push*)`、`antigravity.edit(deploy/*)` 都能写。对上的先把攒着的回复写进对话，再发卡片等人：批准选“允许一次”，拒绝、超时选“拒绝一次”，原因记进这一轮的提醒。等人时 `agy` 也在等这个回复，这一轮的时限（`turn_timeout_secs`）照算。引擎在进程内经 `TurnContext::actions`（`ActionGate`）问，不走 `/mcp`。
  - Codex 自己的命令（2026-12-13，backlog E-20）：岗位规则里有 `codex.shell(<命令前缀>*)` 时，这个岗位的 Codex 不用 `codex exec`，改用 `codex app-server`（逐行 JSON-RPC，`initialize` → `initialized` → `thread/start` 或 `thread/resume` → `turn/start`，等 `turn/completed`）：
    - 规则换成 Codex 自己的命令规则，每轮原子替换 `$CODEX_HOME/rules/ip-action-approvals.rules`（`prefix_rule(pattern = ["git", "push"], decision = "prompt")`）。API key 模式没有规则时删掉这个文件，订阅模式没有规则时仅使用共享目录，不改动其中的规则。
    - 审批策略 `-c approval_policy={granular={rules=true,sandbox_approval=false,mcp_elicitations=false,request_permissions=false,skill_approval=false}}`：只有对上规则的命令来要批准；要放宽沙箱的照旧直接拒绝，不问人（和 `never` 一样）；
    - `thread/start` 和 `thread/resume` 都指定 `approvalsReviewer: "user"`。只有返回的审批人是 `user` 且 `approvalPolicy.granular.rules` 为 `true` 时才发 `turn/start`。旧版 CLI 缺字段或策略不符时停止本轮，避免自动审批代替用户。
    - 收到 `item/commandExecution/requestApproval` 就发卡片，工具名 `codex.shell`，参数是 Codex 拆出的那条命令（`commandActions` 只有一条时用它，如 `git push origin main`，不然用完整的 `/bin/bash -lc '…'`）。批准回 `accept`，命令照样在 Codex 的沙箱里跑；拒绝、超时回 `decline`，这条命令记成“没有执行”，这一轮接着做。改文件的审批（按上面的策略不会来）一律 `decline`；
    - 只能按命令前缀（按空白分的词）问：`codex.shell(git push*)` 管以 `git push` 开头的命令。不带括号（所有命令都问）、`*` 不在最后、`codex.edit(…)`（工作目录里改文件 Codex 不来要批准）启动时拒绝；
    - 用订阅的岗位配置了 `codex.shell(…)` 时，先在部署主机运行 `ip subscription login codex --role <岗位ID> --config ip.yaml`，用官方 CLI 单独登录。查状态和登出分别把 login 换成 status 和 logout。登录、检查和派活共用 `<data_dir>/subscriptions/codex-approvals/<岗位ID的UTF-8十六进制>`，同一岗位共享规则。不会复制、链接或读取共享目录里的凭据，不提供 API key，不改变订阅主人和沙箱限制。会话种类为 `codex:subscription:approvals`，不会续接共享目录的旧会话。去掉规则后恢复原来的共享登录。可继续用带 `--role` 的 logout 清理旧登录，普通 logout 仅退出共享登录。
    - 用 API key 的岗位沿用员工自己的目录。stdio 的 app-server 不认 `CODEX_API_KEY`，用 API key 时加一个从这个环境变量读 key 的提供方（`-c model_provider="ip_openai"`、`model_providers.ip_openai={…,base_url="https://api.openai.com/v1",wire_api="responses",env_key="CODEX_API_KEY"}`），不调登录接口、不把 key 写进文件；会话记录的提供方因此和 `codex exec` 的不同，引擎会话种类记成 `codex:approvals`，不续接 `codex exec` 的旧会话（换执行方的交接摘要照 D-66）；
    - 输出：`item/completed` 的 `agentMessage`、`commandExecution`、`fileChange`、`mcpToolCall` 照 D-24 的写法记进对话；用量取 `thread/tokenUsage/updated` 的 `total`（会话累计，和 `codex exec` 一样做差）；`turn/completed` 的 `status` 不是 `completed` 就算失败。app-server 一轮结束后不会自己退出，整组终止。
  - Claude Code 自己原本要人批准的操作：配了规则的岗位不再加 `--permission-prompts none`，改加 `--permission-prompt-tool mcp__ip__approve_action`，再设 `MCP_TOOL_TIMEOUT` 为时限加一分钟。`/mcp` 上的 `approve_action` 只给配了规则的岗位列出，参数 `{tool_name, input, tool_use_id?}`；对上规则的发卡片等人，回 `{"behavior":"allow","updatedInput":<原参数>}` 或 `{"behavior":"deny","message":…}`；对不上的照旧拒绝，不发卡片。`--allowedTools` 放行的、`acceptEdits` 自动接受的不会来问。
- **通知和渠道**：算“要我处理”（`approval`），标题“<员工> 要执行 <工具>，等你批准”，正文是 `reason` 的预览（照常脱敏），点开去员工的对话；选定后撤掉。外部渠道按 `thread_id` 沿派活关系找绑定的会话，和员工提问的卡片一样发出去。进度表把它算成员工在等人（和员工提问一样，`question`）。App 把它和员工提问放在一起（红灯）。
- **基准**：`ip bench approvals`：一个岗位 20 条规则，每次工具调用取规则加比对（没对上时）的中位数，上限 20 微秒，进 CI。
- **没做的**：
  - Codex 改文件先问人（见上）。没写 `codex.shell(…)` 规则的 Codex 岗位照旧用 `codex exec`、`approval_policy="never"`。
  - 卡片只批准这一次，没有“以后都批准”。
  - 进程重启后不能接着那一轮做：那一轮已经没了，操作没执行。
- **早期测试**（假模型、假主机，当时真实 `agy` 仅做 ACP 握手）：内置循环的 `shell` 对上规则时停住、人没选时命令没跑，批准后跑、拒绝后不跑、1 秒超时按拒绝结掉卡片；没对上的不发卡片；经 `/mcp` 的 `approve_action` 批准回 allow 并带回原参数、对不上规则回 deny 不发卡片；经 `/mcp` 调 `create_task` 被拒绝时不建任务；没配规则的岗位没有 `approve_action`；启动时只结掉这类卡片；那一轮不在了再选只记一句；通知标题；配置校验；Claude Code 的参数；假 `agy` 的 `git push` 对上 `antigravity.execute(git push*)` 时批准、拒绝、2 秒超时各一轮，`ls` 不发卡片；假 `codex app-server` 的 `git push` 对上 `codex.shell(git push*)` 时批准、拒绝（同一对话续接 thread）、超时各一轮，核对参数、规则文件、API key 的提供方、会话种类；Codex 规则的配置校验。另有一个默认不跑的测试 `real_codex_command_approvals_ask_a_human`：真的 codex-cli 0.177.4 连本机的假模型接口（不调真模型），`touch approved.txt` 对上 `codex.shell(touch*)`，拒绝时文件没建、批准时建了，2026-12-13 跑通过；用 API key 的提供方没连过真的 OpenAI。Claude Code 权限提示工具的参数和回复格式照官方文档（`code.claude.com/docs/en/agent-sdk/user-input`、CLI 参考的 `--permission-prompt-tool`）写，没在真的 Claude Code 上核对过。
- **2026-12-29 复验**。WSL2 Linux x86_64 上，模拟 Codex CLI 覆盖两种登录方式的批准、拒绝、超时、会话续接和用量差额，订阅另测非主人拒绝。真实 codex-cli 0.180.0 连本机模拟 Responses 服务，分别在普通与订阅审批目录中验证拒绝不建文件、批准才建文件。没有登录真实订阅或调用付费模型。Windows 上真实 agy 1.6.5 仅验证 ACP initialize 返回协议版本 1，审批行为由模拟 agy 验证。
- **2026-12-30 [真实账号验收](acceptance-2026-12-30-engine-approvals.md)**。Codex 订阅和 Antigravity 的命令审批均已验证批准、拒绝和超时。等待时长为整分钟时显示分钟，否则按配置的秒数显示，默认仍为 15 分钟。

## 7. 待定问题

| 编号 | 问题 | 建议 | 状态 |
| --- | --- | --- | --- |
| Q-01 | Slack 私信：每条顶层私信开一段新会话，还是一个人一段长会话？ | 结论：和频道统一，按线程划分，每条顶层私信开一段新会话，回复在线程里（D-12） | 已关闭 |
| Q-02 | 系统消息要不要发到渠道？比如“这轮工作失败”。可是任务结果也是系统消息，协调员对话里会很吵 | 结论：给系统消息加类型，渠道只发 `turn_failed`，见 D-26 | 已关闭 |
| Q-03 | Slack 用户名写进 `Author::Human` 时，要不要加前缀和控制台用户区分？路由规则的 `from` 条件按名字匹配 | 结论：名字不加前缀，另记来源渠道和用户 id；`from` 对渠道用户只按 id 匹配，见 D-27 | 已关闭 |
| Q-04 | Codex 进程要不要再套一层 bubblewrap？ | 结论：第一版不套，依靠 Codex 自带的沙箱、清空的环境变量和独立的 `CODEX_HOME`（D-22）。2026-12-09 改为 Linux 上套（D-73），所有外部引擎都套，`sandbox.engines: false` 关掉 | 已关闭 |
| Q-05 | 系统提示词用标准输入传，还是用 Codex 的指令配置项传？ | 结论：用标准输入传，放在第一轮输入的最前面，续接时不再重复（D-22） | 已关闭 |
| Q-06 | 什么时候做 HTTP Events API？超出一轮的预算要不要中途终止？ | 都等第一个真实客户的需求再定 | 待定 |
| Q-07 | Slack 逐字输出：Slack 新出了流式发消息接口（`chat.startStream` / `appendStream` / `stopStream`） | 第二版再考虑，开工前核对接口和限流 | 待定 |
| Q-08 | 两个 ip 进程连同一个 Slack 应用（高可用） | 第一版不支持，文档里写明只能单实例 | 待定 |

---

## 8. 参考

- Slack Socket Mode：<https://docs.slack.dev/apis/events-api/using-socket-mode/>
- Slack 流式发消息：<https://docs.slack.dev/reference/methods/chat.startStream/>
- Codex 非交互模式（`codex exec --json`、`resume`）：<https://developers.openai.com/codex/noninteractive>
- Codex MCP 配置（`url`、`bearer_token_env_var`）：<https://developers.openai.com/codex/mcp>
- 本仓库：`rust/README.md`（M0/M1 清单），`docs/ip/nightly-lab-reference.md`（后续功能参考），`docs/ip/m2-acceptance.md`（真实验收手册）

上面 Slack 和 Codex 的细节写于 2026-11-10，没有逐条对照官方文档原文核对（当时的环境访问不了这两个文档站）。开工时请核对一遍，有出入就改这里。

---

## 9. 控制台和 App 用的 `/ws` 协议

`/ws` 的请求和回复格式见 `rust/web/src/types/`（ts-rs 生成）。这一节只记连接层面的约定：桌面端和手机端 App（`docs/ip/apps-plan.md`）要靠它们断线重连、发现版本不一致。

### D-29 协议版本号和事件补发 · 提议（backlog F-6）

背景：手机网络常断，断开期间的事件就丢了，控制台只能把列表整个重新拉一遍。桌面 App 自带一份控制台代码，连的主机版本可能和它不同，要能发现。

- 连上后服务先发一帧 `hello`：`{"type":"hello","protocol":1,"epoch":"<本次启动的标识>","seq":<从哪个序号接着推>,"resumed":<是否补发>}`。`protocol` 是协议版本号，只有不兼容的改动才加一；客户端发现和自己的不同时提示更新。客户端收到 `hello` 才算连上。
- 事件帧带序号：`{"type":"event","seq":123,"event":{...}}`。序号从 1 起，每次启动重新编号，所以要和 `epoch` 一起用。
- 服务端留最近 4096 个事件，合计不超过 4 MiB，已经编好号、序列化好。
- 重连时客户端在地址里带上 `since=<收到的最后一个序号>&epoch=<上次的 epoch>`。`epoch` 对得上、`since` 之后的事件都还留着，就回 `resumed: true`，先补发这些事件再接着推新的；否则回 `resumed: false`，客户端重新拉列表。
- 不带 `since` 的连接（第一次打开）不补发，`hello.seq` 是当前最新的序号。
- 连接中途跟不上（广播通道溢出）时，先从留着的事件里补；补不上才发 `lagged`，客户端重新拉。`lagged.skipped` 是跳过的事件数，不知道时为 0。
- 只有一个转发任务给事件编号、序列化，各连接直接发同一份文字，不再每个连接各序列化一遍。转发任务在第一个连接进来时启动，之前的事件没有连接要补，不留。
- 地址里的 `since`、`epoch` 不是秘密；来源检查和令牌检查照旧在升级之前做。
- 测试：重连补发、`epoch` 不对、补不上、中途溢出后从留着的事件补上、序号连续。基准 `ip bench events`：编号转发的吞吐、补发 4096 个事件的耗时。

### D-30 设备配对和设备令牌 · 提议（backlog F-7）

背景：现在所有人共用一个访问令牌，丢了只能换掉整个令牌，消息也分不清是谁发的。手机和电脑 App 要每台设备一个令牌（`docs/ip/apps-plan.md` 4.2、4.4）。

- 配对码：6 位数字，2 分钟内有效，只能用一次。`ip device pair --name <设备名> [--url <控制台地址>]`（直接写库，服务在运行时也能用）或控制台“设备”页生成；给了控制台地址就附上二维码，内容是 `<控制台地址>/#/pair/<配对码>`。库里只存 SHA-256(配对码 id + 配对码)。
- 换令牌：`POST /pair`，正文 `{"code":"123456"}`，来源检查和 `/ws` 一样。成功回 `{"token":"ipd_…","device":{...}}`，令牌只出现这一次；配对码不对、过期或用过回 400；一个有效期内猜错 10 次，作废所有待用的配对码，回 429。
- 设备令牌以 `ipd_` 开头，约 244 位随机数，库里只存 SHA-256。设备名由生成配对码的人定，设备自己改不了。
- `/ws` 认两种令牌：共用令牌，或某台设备的令牌。用设备令牌连上的连接，请求里的 `author` 一律换成设备名。
- 新请求：`who_am_i`（这个连接是哪台设备、什么权限）；`list_devices`、`create_pairing`、`rename_device`、`revoke_device` 要“管理”权限（D-31）。吊销后这台设备的连接立即断开，令牌作废。
- 存储：设备和待用的配对码放在设置表的 `devices`、`device_pairings` 两个键里，整份读写。设备列表只有服务进程写；配对码 `ip device pair` 也会写，所以“只能用一次”靠设备记录里的配对码 id 保证，不靠删掉配对码。
- 最后在线时间在连上时更新，至少隔 1 分钟写一次库。
- 测试：配对、只能用一次、过期、猜错太多次、旧的配对码列表被写回也换不了第二次、改名、吊销后断开、设备署名、设备不能管理设备、跨来源换令牌被挡。

### D-31 设备权限 · 提议（backlog F-8）

背景：配对过的设备不该都能改路由规则、清空记忆、管理别的设备（`docs/ip/apps-plan.md` 4.3）。

- 每台设备一档权限：`daily`（日常）或 `admin`（管理）。新配对的设备是 `daily`；D-30 之前存下、没有这一项的设备也按 `daily` 算。共用令牌（以及本机不设令牌时）等同 `admin`。
- `/ws` 每个请求先看权限：`admin` 什么都能做；`daily` 只能用 `ws.rs` 里 `daily_allows` 列出的请求类型，其余回错误“这台设备是‘日常’权限…”。没列出的都算 `admin`，以后新加的请求类型也一样，要给日常设备用得明确加进去（默认拒绝）。
- `daily` 能用的：`list_roles`、`list_agents`、`spend_today`、`list_threads`、`history`、`search`、`route`、`send`（D-51 起可以带附件）、`upload_attachment`、`read_attachment`、`list_tasks`、`create_task`、`update_task`、`list_approvals`、`resolve_approval`、`list_reports`、`read_report`、`who_am_i`，外加两个只读的：`list_rules`（新对话默认要不要自动分派，看有没有路由规则）、`list_memory_off_threads`（对话页顶上显示这个对话进不进岗位记忆），以及星图上拖员工换轨道的 `list_orbit_pins`、`set_orbit_pins`（D-40）和只读的进度表 `list_progress`（D-43），星图上调星球大小的 `list_agent_importance`、`set_agent_importance`、`clear_agent_importance` 和只读的 `list_resource_contention`（D-47），以及只读的定时任务表 `list_schedules`（D-48）和叫停员工手上工作的 `stop_agent`、`pause_agent`、`resume_agent`、`list_paused_agents`（D-57）（D-49），以及只读的节点列表 `list_nodes`（D-68）。改路由规则、规则草案、定时任务（立即运行、在线改，D-46）、记忆（看、改、抹掉、清空、开关对话记忆）、设备管理、节点管理（D-68），以及只读的模型槽列表 `list_model_slots`（D-53，只有管理设备的表单用）都只给 `admin`。
- 新请求 `set_device_scope {device_id, scope}`，要 `admin`，回改完后的 `DeviceInfo[]`。`DeviceInfo` 和 `who_am_i` 的回复多了 `scope`；`who_am_i` 原来的 `can_manage_devices` 去掉。
- 每个请求按设备现在的名字和权限算：改名、改权限后，连着的连接下一个请求就生效，不用重连；吊销到断开之间的请求一律拒绝。
- 管理设备可以改所有设备的权限，包括自己；共用令牌一直是 `admin`，不会把自己锁在外面。
- 控制台：`daily` 设备不显示“路由规则”“记忆”两页，任务页不显示定时任务，对话页的记忆开关不显示，不发只给 `admin` 的请求；“设备”页只显示这台设备自己。`admin` 的“设备”页每台设备一个权限下拉框，给“管理”前要确认。
- 测试：新设备是 `daily`、旧记录没有这一项也是 `daily`、日常能用和不能用的请求各列一遍、给了 `admin` 不重连就能用、收回后又不能用。

### D-32 通知规则 · 提议（backlog F-9）

背景：手机和电脑上要知道“有事等我”，但不能什么都推（`docs/ip/apps-plan.md` 第 5 节）。什么时候通知由服务端统一决定，网页、PWA、以后的桌面 App 和 Web Push（F-10）都照这一份。

- 规则（`notify.rs` 的 `Rules`）。一个任务从运行时收事件，挑出这几种：

  | 事件 | 级别 | 标题 | 标签 |
  | --- | --- | --- | --- |
  | 新审批卡（路由拿不准、一般问题） | `needs_me` | “这条消息该交给谁？”“等你决定” | `approval:<id>` |
  | 员工提问 | `needs_me` | “<员工> 在问你” | `approval:<id>` |
  | 一轮失败 | `needs_me` | “<员工> 这一轮失败了”，正文是错误的第一行 | `thread:<id>` |
  | 人派的任务受阻 | `needs_me` | “任务受阻：<标题>” | `task:<id>` |
  | 一轮结束且员工说了话 | `all` | “<员工> 回复了”，正文是这一轮最后一条回复 | `thread:<id>` |
  | 人派的任务完成 | `all` | “任务完成：<标题>”，正文是交回的结果 | `task:<id>` |

  定时任务触发的一轮失败也走“一轮失败”。员工派给员工的任务不通知人（结果交回派活的员工）。任务状态没变不重复通知。审批卡被选定、受阻的任务又动起来时，发撤销（`dismiss`），各端按标签撤掉那条通知。
- 预览：只看去掉代码块和表格后的开头 2 KB，先脱敏（和记忆用同一套 `redact`），再去掉 Markdown 记号，取头两句、最多 120 个字。开头一段里还有没配对上的私钥开头时，从那里起都不要。
- 每台设备一份设置 `NotifySettings`：`level`（`off`、`needs_me` 默认、`all`）、`muted_roles`（这些岗位的事不通知）、`mute_until_ms`（静音到）、`preview`（带不带正文）。共用令牌连上的控制台共用一份（存在 `shared` 名下）。存在设置表的 `notify_settings` 键里；设备吊销时删掉它那份。
- 新请求 `get_notify_settings`、`set_notify_settings {settings}`，日常权限就能用（改的是自己的）。
- 新的服务端帧：`{"type":"alert","alert":{kind, level, title, body, tag, thread_id?, role_id?, at_ms}}`，已按这个连接的设置筛过、关了预览时 `body` 为空；`{"type":"dismiss","tag":"..."}` 一律发。这两种帧不编号，断开期间的不补发。
- 控制台：页面开着但不在前台（隐藏或没有焦点）时弹系统通知，有 Service Worker 时用它弹（手机浏览器只认这种），点开去那个对话或“待办”；在前台时不弹。地址 `#/chat/<对话 id>` 打开那个对话。“设备与通知”页改设置。
- 页面关掉后的推送见 D-33（F-10）。
- 基准 `ip bench notify`：每个事件过一遍规则的吞吐（一轮 50 段文字加一条约 4 KB 的回复），一次预览的耗时。
- 测试：规则逐条、设置筛选（级别、岗位、静音、预览）、预览去掉代码块表格和密钥、按设备存取、两个连接按各自设置收到通知和撤销。

### D-33 Web Push · 提议（backlog F-10）

背景：D-32 的通知只在控制台开着时能弹，关掉页面、手机锁屏就收不到。第一版用 Web Push（`apps-plan.md` 5.3）：主机直接发给浏览器厂商的推送服务，内容端到端加密，项目方不运营任何服务。

- 密钥：主机第一次用到时生成一把 P-256 的 VAPID 密钥，存在设置表的 `webpush_vapid` 键里（PKCS#8，base64url）。换掉它，所有订阅都要重新订；控制台打开时发现公钥变了会自己重订。
- 加密和签名（`webpush.rs`）：负载按 RFC 8291 加密（`aes128gcm`，每条推送一把临时密钥和随机盐），请求头按 RFC 8292 带 VAPID（ES256 的 JWT：`aud` 是推送服务的源，`exp` 12 小时，配了 `push.contact` 时带 `sub`）。用的是 rustls 已经编进来的 `aws-lc-rs`，没有新的密码学依赖。加密逐字节对过 RFC 8291 附录 A 的例子。
- 负载：`{title, body, tag, thread_id?, silent?}` 的 JSON，最多 3000 字节；标题和正文和 `/ws` 上的 `alert` 一样，已按这台设备的设置筛过、关了预览时正文为空。请求头 `TTL` 一天；`Urgency` 要我处理的是 `high`，其余 `normal`；`Topic` 是标签的 SHA-256 取 base64url 的前 32 个字符，同一件事还没送达的旧推送被新的替换。
- 订阅：新请求 `push_key`（回 `{public_key}`）、`subscribe_push {endpoint, p256dh, auth}`、`unsubscribe_push {endpoint}`，日常权限就能用，订阅记在这台设备名下（共用令牌记在 `shared` 名下）。存在设置表的 `push_subscriptions` 键里；同一个地址再订一次替换旧的；一台设备最多 5 个、全部最多 500 个。设备吊销时删掉它的订阅。
- 只发给已知的推送服务，防止把主机当跳板去连内网：`https://`、没有端口和用户名，主机是 `fcm.googleapis.com`、`web.push.apple.com`，或以 `.push.services.mozilla.com`、`.notify.windows.com` 结尾。`p256dh` 要是 65 字节、能解析的 P-256 公钥，`auth` 要 16 字节。不跟随跳转。推送服务回 404 或 410 时删掉那个订阅。同时在发的最多 16 个，单个请求 10 秒超时；日志里不写订阅地址。
- 不重复打扰：新请求 `presence {active}`，页面在前台时每 20 秒报一次 `true`，切走、失焦时马上报 `false`；30 秒内报过 `true` 的设备不推（页面自己更新）。开了推送的页面不再自己弹系统通知，免得一件事弹两次。
- 撤销：`dismiss` 只发给之前推过这个标签的订阅（每个订阅记最近 64 个），发一条同标签、静音的“已在别处处理”，正文是原来的标题，把旧通知盖掉。浏览器要求每次推送都显示通知，所以做不到直接撤掉。
- 配置：`ip.yaml` 新增 `push: { contact: mailto:… }`（可选，`mailto:` 或 `https://` 开头）。按苹果的文档，发给 Safari 的推送要带联系方式。
- 控制台：Service Worker 收到推送就弹通知（同标签替换），点开和 D-32 一样去那个对话。“设备与通知”页多一行“推送”：浏览器不支持时说明原因（要 HTTPS；iPhone 要 iOS 16.4 以上并添加到主屏幕），支持时一个“开启推送”按钮，开了显示“关闭推送”。
- 和 `apps-plan.md` 5.2 不同：“同一个人在别的设备上 30 秒内有操作时不推”没做。现在没有“人”这一层，只有设备，一个人的手机和电脑是两台设备，没法知道是同一个人。做了账号以后再加。
- 基准：`ip bench notify` 加了一项，加密并签名一条推送的耗时。
- 测试：RFC 8291 例子逐字节、VAPID 签名能用公钥验过、只认已知推送服务、在前台的设备过期、`Topic` 长度；`/ws` 集成测试用假推送服务走一遍订阅、审批推送（解密后核对内容和请求头）、410 删订阅、在前台不推、处理后推“已在别处处理”。没有在真的 FCM、苹果、Mozilla 推送服务上跑过。

### D-34 桌面 App 连主机 · 提议（backlog F-11）

> 2026-12-02：Tauri 桌面 App（`apps/desktop`）已删掉，桌面改用 Flutter 版（apps-plan Q-10）。控制台里给壳用的代码一起删了；下面第一条（`origin.rs` 放行三个 Tauri 来源）也删了，这三个来源现在和别的不同源来源一样不认。本节留作记录。

背景：桌面 App（`apps/desktop`，Tauri 2）自带一份控制台，不加载主机上的网页（`apps-plan.md` Q-4）。它的网页来源是 App 自己的，和主机地址不同源，原来的来源检查会把它挡在 `/ws` 外面。

- 来源检查（`origin.rs`）：主机配了访问令牌时，额外接受桌面 App 的三个来源 `tauri://localhost`（macOS、Linux）、`http://tauri.localhost`、`https://tauri.localhost`（Windows），连接照样要令牌。没配令牌时不接受：`tauri.localhost` 这种名字万一被解析到别处，别的网页也能带上这个来源，不能拿它当免令牌的凭据。`allowed_origins` 的写法不变，也不用写这几个。
- 配对：App 在壳里（Rust）发 `POST /pair`，不带 `Origin`，按非浏览器客户端处理，主机不用开跨域。配对码只能用一次，App 先确认系统钥匙串存得进去再发。
- 令牌：存在系统钥匙串，服务名 `intelligent-position`、账户名是主机地址；主机地址记在 App 配置目录的 `host.json`。换主机时删掉旧主机的令牌。网页每次打开时向壳要一次，用法和浏览器里一样（`/ws?token=`）。
- 壳只给网页 7 条命令（`get_host`、`pair`、`save_token`、`forget_host`、`notify`、`open_url`、`set_pending`），Tauri 的权限声明只有 `core:default`。`open_url` 只认 http、https、mailto。
- 通知：桌面 App 不订 Web Push（D-33），关窗口后常驻托盘、连接不断，照 D-32 的 `alert` 弹系统通知，窗口在前台时不弹。点通知现在只能把窗口叫出来。
- 测试：来源检查加了一条（配了令牌时接受这三个来源，没配时不接受，相近的写法不接受）；壳的主机地址规整有单元测试。真的 App 在 Linux（Xvfb、GNOME 钥匙串）上跑过配对、存令牌、连上、重开读回令牌；其余用 Playwright 加假的壳核对。macOS、Windows 没跑过。

### D-35 手机 App 的锁屏推送 · 提议（backlog F-21）

背景：Flutter 手机 App（`apps-plan.md` 第 9 节）开着、在后台还没被系统杀掉时，照 D-32 的 `alert` 弹本地通知（F-16）；锁屏久了、App 被杀以后，连接断了就收不到。原生 App 订不了浏览器的 Web Push（D-33），要走苹果的 APNs 和谷歌的 FCM。维护者 2026-11-21 定：项目运营一个推送中转，官方 App 装上就能收（Q-11）。

思路：**主机照旧发 Web Push**（RFC 8291 加密、RFC 8292 的 VAPID，D-33），中转在主机眼里就是又一个推送服务。手机 App 自己生成 Web Push 的密钥对，向中转登记拿到订阅地址，再用 D-33 已有的 `subscribe_push` 告诉主机。中转只见密文，解密在手机上做。协议不变：不加请求、不改帧。

- **中转（`ip-relay`，新的独立程序，代码在本仓库）**：
  - `POST /register {platform: "apns" | "fcm", token}`：`token` 是手机从 APNs 或 FCM 拿到的设备推送令牌。回 `{endpoint}`，地址是 `https://<中转>/w/<封条>`，封条是用中转自己的密钥（AES-256-GCM，从环境变量读）加密的 `{platform, token}`。中转不需要数据库，不存令牌。
  - `POST /w/<封条>`：照 Web Push 推送服务的样子收。请求体是 `aes128gcm` 的密文，原样转出去：APNs 用 `mutable-content` 的通知，由 iOS 的通知扩展（Notification Service Extension）解密后显示；FCM 用数据消息，由 Android App 的后台处理解密后弹通知。`Urgency: high` 的用高优先级，`Topic` 转成 APNs 的 `apns-collapse-id` 和 FCM 的 `collapse_key`，`TTL` 照转。成功回 201；APNs、FCM 说令牌失效时回 410，主机照 D-33 删掉这个订阅。
  - 只做转发：不解密、不记推送内容和令牌，日志只记次数和错误码。按来源地址和封条限流，单个请求体最多 3000 字节。
  - 凭据：APNs 用 `.p8` 签名密钥（Team ID、Key ID、App 的 Bundle ID），FCM 用 HTTP v1 接口和服务账号。全部经环境变量给中转（`IP_RELAY_*`，清单在 `crates/ip-relay/src/main.rs` 开头），不进仓库。封条密钥用 `ip-relay keygen` 生成；换了它，旧地址全部失效，App 下次打开时重新登记。
  - 基准 `ip bench relay`：打开封条、读请求头、拼好转给 APNs 的请求体，一条的中位数不超过 0.2 毫秒（不含网络往返）。
- **主机**：
  - `webpush.rs` 的白名单多认中转的主机名。官方中转的域名定下来后写进默认名单（2026-12-02：`push.openip.tech`，在 mobius 上）；自己搭中转的人在 `ip.yaml` 里加 `push: { hosts: [push.example.com] }`。只写主机名，照样只认 `https://`、不带端口和用户名、不跟随跳转；不让 App 登记任意地址，免得把主机当跳板连内网（和 D-33 同一个理由）。
  - 负载上限从 3000 字节降到 2800：APNs 和 FCM 的消息上限都是 4 KB，密文转成 base64 再加上外层字段要放得下。
- **App**：
  - 连上主机、要到系统通知权限后，拿设备推送令牌（iOS 向 APNs 要，Android 向 FCM 要），生成 P-256 密钥对和 16 字节的 `auth`，向中转登记，再 `subscribe_push`。私钥放系统安全存储；iOS 的通知扩展要读到它，放在 App 和扩展共用的钥匙串分组里。不上传。
  - 收到后按 F-16 的规则弹通知：同标签替换；`silent` 的“已在别处处理”直接按标签撤掉原来那条（原生 App 能做到，浏览器做不到）。点通知去那个对话，没有对话的去“待办”。
  - 推送令牌、中转地址变了就重新登记、重新 `subscribe_push`（同一台设备同一个地址替换）。在“我”页关掉锁屏推送、断开主机时 `unsubscribe_push`；设备被吊销时主机已经会删它的订阅（D-33）。
- **不重复打扰**：App 已经按 D-33 报 `presence`（F-16），在前台时主机不推。App 在后台但连接还在时，`alert` 和推送都会到：两边用同一个通知 id（标签的 FNV-1a，和 F-16 一样），后到的只替换、不再响铃（Android 的 `setOnlyAlertOnce`）。
- **Android 的实现**（F-21 之四）：收 FCM、解密、弹通知都在原生代码里（`IpPush.kt`、`WebPushCrypto.kt`），App 被杀掉后 FCM 叫起服务就能弹，不用启动 Flutter。中转在 FCM 的数据消息里另带 `urgency`（`high` 或 `normal`），App 按它选“要我处理的”或“员工回复和任务完成”通知渠道。私钥用 Android Keystore 里的一把 AES 密钥包起来，存在应用私有的 SharedPreferences。Firebase 的配置不进仓库（没有 `google-services.json`），构建时用 `-PIP_FCM_*` 给；中转地址用 `--dart-define=IP_PUSH_RELAY` 给。
- **iPhone 的实现**（F-21 之五）：中转发 `mutable-content` 的通知，标题“intelligent-position”、正文“有一条新通知”是解不开时的兜底，密文放在 `userInfo["ip"]`。通知扩展（`apps/flutter/ios/NotificationService/`）用钥匙串里 App 和扩展共用分组中的私钥解开，改写标题、正文，`threadIdentifier` 用 `thread_id`；解不开时照兜底显示。iOS 不让通知扩展什么都不显示，所以 `silent` 的“已在别处处理”是撤掉同一件事的旧通知（App 自己弹的按 FNV-1a 的 id，之前的推送按记下的标签），再显示一条不响铃、不亮屏（`passive`）的；同一件事已经显示过的（App 在后台还连着时按 F-16 弹过），新到的推送撤掉那条、自己只替换不响铃。私钥和 `auth` 的钥匙串属性是“首次解锁后、只在这台设备”：手机重启后还没解锁过时收到的解不开，显示兜底；不进备份。App 里（`ios/Runner/IpPush.swift`）向 APNs 要设备令牌（小写十六进制交给中转），每次启动重新要一次，变了告诉 Flutter 那边重新登记；点通知按 `userInfo` 里记的对话去那个对话或“待办”，不是锁屏推送的通知交给 flutter_local_notifications。方法通道 `ip/push` 和 Android 是同一套。APNs 的通知里没有 `urgency`，iPhone 不分两种通知。
- **要维护者准备的**：苹果开发者账号（APNs 密钥，并用它给 iOS App 签名，Q-12）；一个 Firebase 项目（FCM 服务账号，Android App 的 `google-services.json`）；跑中转的主机和域名。没有这些之前，中转和 App 只用假的 APNs、FCM 测。
- **Android 的依赖**：收 FCM 要谷歌 Play 服务（闭源）。官方 App 接受这一点；以后可以加 UnifiedPush 给没有 Play 服务的手机，主机这边不用再改。
- 测试：主机加白名单的单元测试（`push.hosts` 里的认、相近的写法不认）和配置检查；`/ws` 集成测试用假中转走一遍 App 式的订阅。中转用假的 APNs、FCM 测登记、封条解不开、转发的字段、令牌失效回 410、限流。App 用假的推送通道测登记、换令牌、关掉、收到后解密弹通知和撤销。没有在真的 APNs、FCM 和真手机上跑过之前，不写“可用”。

### D-40 App 桌面外壳的协议补充 · 提议（backlog F-23）

背景：Flutter App 的宽窗口外壳（2026-11-27 合并）列了一份后端适配清单（`docs/ip/flutter-desktop-backend-adaptation.md`）。这一条是其中第一批：协议小改动、能立即用上的三项（清单第 5、9、1 项）。

- **对话的最后回复员工**（清单第 5 项）：`ThreadSummary` 加 `last_agent_id`（`AgentId | null`）。员工发的消息写入时更新，人和系统的消息不动它；员工还没说过话时为空。`threads` 表加 `last_agent_id` 列（迁移 0002），已有的对话按 `messages` 的写入顺序补一次，从 SQLite 旧库导入后也补。App 用它把对话归到员工名下，重启后员工左栏也能看到没挂在任务、审批上的历史对话；App 本地知道的（刚发给另一位员工、他还没回）不被覆盖。
- **协调岗位标记**（清单第 9 项）：`Role` 加 `coordinator`，`ip.yaml` 里写 `coordinator: true`，最多一个岗位标，标了两个启动时报错。只是标记，不改这个岗位的工具、提示词和路由。是 false 时协议里不带这一项（TS 里是 `coordinator?: boolean`），旧主机也一样没有，客户端按 false 读。App 的星图：有岗位标了就让它的员工坐中心的太阳，标了的岗位没有员工时太阳空着；一个都没标（旧主机、ip.yaml 没写）才退回按 id、名字猜。示例配置给协调员标上。
- **星图轨道表**（清单第 1 项）：App 宽窗口的天穹有三条固定轨道（0 内环、1 中环、2 外环），人能把员工拖到某条轨道上固定住，满环时 App 按确定的规则把别人挤到外侧（规则在 `apps/flutter/lib/src/ui/shell/orbit.dart`）。主机只存结果、校验、广播，不重算挤人。
  - 新类型 `OrbitPin { agent_id, orbit_track: 0..2, orbit_pinned_at: Unix 毫秒 }`（`ip-core`）；没固定的员工不在表里，按紧急度自动排轨。
  - `list_orbit_pins`：回复 `OrbitPin[]`，按员工 id 排；已经不在组织里的员工不列（记录留在库里，同一个 id 加回来时还在原来的轨道上）。
  - `set_orbit_pins { changes: [{ agent_id, orbit_track?, orbit_pinned_at? }] }`：一次拖放改动的几位员工（拖进去的和被挤出去的）一起提交。`orbit_track` 为空是取消固定；`orbit_pinned_at` 省略时用主机收到的时间。同一位员工出现几次以最后一次为准。员工不存在、轨道不是 0 到 2、时间是负数时整批不改，回错误；一次最多 256 项。回复改完后的整张 `OrbitPin[]`。
  - 表真的变了才推事件 `orbit_pins_changed { pins: OrbitPin[] }`（整张表），各端直接换上；它照常编号、断线补发（D-29）。不发通知。
  - 存在设置表的 `star_map.orbit_pins` 键里，整份读写，读改写由一把锁串行化。
  - 权限：两个请求都给 `daily`（日常使用，各设备共用一张表）。
  - App：连上时拉一次表，主机上的员工以主机为准，本地新建的 Bot（主机上还没有）和演示星球照旧只留在本机；拖放落位后把主机上员工的改动交上去，主机拒了就重新拉表盖回去；旧主机没有这个请求时只留在本机。审批通过后解除固定（清单第 2 项）还在本机做，等第 2 项落到主机。
- 不加 `ip bench`：三项都不在热路径上（拖放由人触发，对话列表多读一列）。
- 测试：存储（写入更新、人的消息不改归属、迁移补旧对话、旧库导入后补）；组织（标两个报错、false 不出现在 JSON、旧 JSON 按 false 读、示例配置只标了协调员）；`/ws`（日常设备能改、整批校验、同一员工以最后一次为准、别的连接收到事件、重启后还在、删掉的员工不列、取消固定）；App（对话归属并进左栏、按标记找太阳并退回猜名字、轨道表随主机和事件换、只交主机上的员工、被拒后重拉、旧主机不发请求），都在假模型、假主机上。

### D-41 任务完成待验收 · 提议（backlog F-23 ②）

背景：App 桌面外壳的后端适配清单第 2 项。员工交回的活，有些要人看过才算完：App 里这位员工的星球先离轨停泊，等人通过或打回。原来员工设 done 就直接结项、回报派活人，人没有拦一道的地方。

- **哪些任务要验收**：`Task` 加 `needs_approval`。建任务时人勾上（`create_task` 加可选的 `needs_approval`），或负责人的岗位在 `ip.yaml` 里写 `approve_completion: true`（建任务时、换负责人时按新岗位补上）。员工用工具建的任务只看岗位配置。都不配时行为和原来一样。两个字段是 false 时协议里不带，旧主机也一样没有。
- **新状态** `pending_approval`（已完成、等人验收）。只由主机设置：直接设成它回错误。它不算结束，派活的对话里同一人派的其他任务照旧等它；负责人这一轮失败时也不把它改成受阻。
- **交回**：要验收的任务被员工（不是人）设成 done 时，改成 `pending_approval`，结论照常存进 `result`，并发一张验收卡片：`ApprovalSubject::TaskCompletion { agent_id, task_id, thread_id? }`，`agent_id` 是负责人（没有负责人时是交回的员工），`thread_id` 是负责人做事的对话，结论放在卡片的 `reason`。选项固定：0「通过」、1「打回修改」。这时不回报派活的对话、不叫回派活人。员工的工具结果告诉它“已交给人验收，结束这一轮”。人直接把任务设成 done 就是验收了，不发卡片。
- **等验收时**：员工、人都不能直接改这个任务（回错误）。例外是人在任务页把它改成 done 或 in_progress：主机当作在它的验收卡片上选通过或打回（卡片照样记成被选定，署名是改的人）。
- **通过**：任务变成 done；负责人的对话里写一条“X 验收通过”的系统消息（不叫醒负责人）；照常回报派活的对话（回报里加“X 验收通过”），派活的员工被叫回来。主机解除这位员工在星图上的轨道固定（D-40，推 `orbit_pins_changed`），让他回到自动排轨。
- **打回**：任务变成 in_progress；`resolve_approval` 加可选的 `note`（人附的话），打回时把它作为“要改的”写进负责人的对话（没写时提示他先用 `ask_human` 问清楚），叫负责人接着改；改好后照旧设 done，再发一张新卡片。打回不动轨道固定。
- **通知和渠道**：验收卡片算“要我处理”的通知，标题“X 交了任务，等你验收”，点开去负责人的对话；`pending_approval` 本身不另发通知。外部渠道按卡片的 `thread_id`（负责人的对话）沿派活关系找绑定的会话，和员工提问的卡片走同一条路；在渠道里选，和在 App 里选一样处理（不带 `note`）。渠道这条路没写专门的测试。
- **控制台**：待验收的任务在任务页显示“待验收”（不能选），改成“已完成”“进行中”等于通过、打回；验收卡片显示交回的员工和“查看对话”。
- 不加 `ip bench`：交回和验收由人和员工的动作触发，不在热路径上。
- 测试：运行时（岗位配置打开验收、交回变待验收并发卡、派活人不被叫回、等验收时不能改、不能直接设待验收、打回带意见并叫回负责人、再交再通过后回报派活人、人直接设 done 不发卡）；通知（验收卡片的标题和对话）；`/ws`（建任务勾上、交回推卡片、等验收时取消被拒、打回带 `note`、任务页改 done 等于选通过、通过后解除轨道固定）；App（解析卡片的员工、对话、任务，和待验收任务去重；点“打回修改”先弹框填要改什么，取消不打回，填了作为 `note` 发出，演示项不弹；任务页显示待验收、选已完成发 `update_task`；新建任务勾“做完要我验收”）。都在假模型、假主机上。

### D-42 在线改组织 · 提议（backlog F-23 ③）

背景：App 桌面外壳的后端适配清单第 3 项。右下角“+ 新建 Bot”原来只在 App 本地闭环，主机上的岗位和员工只能改 ip.yaml 重启。维护者 2026-11-27 定：在线改动存数据库，启动时合并到 ip.yaml 的组织上（和路由规则一样），不写回 ip.yaml。

- **新请求**（都要“管理”权限，D-31 不变：日常设备一律拒绝）：
  - `create_role { role }`：字段和 ip.yaml 的岗位一样。回复建好的 `Role`。岗位 id 只能有字母、数字、`-`、`_`，不能和已有的重。
  - `create_agent { agent_id, role, name, tools?, celestial_style? }`：新建并启动一位员工，`tools` 省略时是 true。回复他的 `Agent`。
  - `update_agent { agent_id, name?, role?, tools?, celestial_style? }`：没给的不改，`celestial_style` 给空字符串是清掉；ip.yaml 里的员工也能改。回复改完的 `Agent`。
  - `delete_agent { agent_id }`：ip.yaml 里的员工也能删。回复 `null`。他的对话、任务、记忆和工作目录都留着。
  - 每次改完推事件 `org_changed { roles, agents }`（改完后的全部岗位和员工），各端直接换上；它照常编号、断线补发（D-29），不发通知。
- **校验和 ip.yaml 一样**：每次改动都把“ip.yaml + 存下的改动 + 这次的改动”拼成一份完整配置，整份过一遍 ip.yaml 的校验（模型要写成 `<端点>/<模型>` 且端点存在、设了预算就要有价格、最多一个协调岗位、外部引擎的岗位要工作目录、定时任务和渠道指定的员工要在、路由规则指向的岗位和员工要在……），再用现在生效的路由规则和改后的组织编一遍路由。不过就回错误，什么都不动。员工名字不能为空。
- **工作目录**：在线建的员工只用默认工作目录 `<data_dir>/workspaces/<id>`，不能指到主机上别的目录（那等于让一台设备决定员工的 shell 能碰哪里）；ip.yaml 里指定了工作目录的员工改了以后照旧用它。外部引擎、MCP 服务器、数据源照 ip.yaml 按岗位配，在线建的岗位没有这些。
- **重启员工**：改名字、岗位、工具要把这位员工停掉再启动；他正在干活（有没处理完的工作）时回错误“正在处理工作，等这一轮做完再改”，不打断进行中的一轮。删员工也一样。只改星图形态不用重启。运行时加了 `remove_agent`、`set_agent_style`。
- **存储**：改动存在设置表的 `org.console` 键里，整份读写，由一把锁串行化（和保存路由规则也互斥）：新建或改过的岗位（按 id 整个替换 ip.yaml 里的）、新建或改过的员工（按 id 替换 ip.yaml 里的名字、岗位、工具、形态）、删掉的 ip.yaml 员工。运行时先改，再存；存失败时回错误说明“已经生效，但重启后会回到原来的样子”。
- **启动时**：读出改动，合并后整份校验；通过就用合并后的组织启动，不通过（比如 ip.yaml 删了它用到的端点）记一条警告、这次只用 ip.yaml，存下的改动先不删，下一次在线改动成功时才覆盖。
- **星图形态**：`Agent` 和 ip.yaml 的员工加可选的 `celestial_style`：`mercury`、`venus`、`earth`、`mars`、`jupiter`、`saturn`、`uranus`、`neptune`、`star` 之一，不能是 `sun`（留给协调员）；没写时 App 按 id 自己挑，协议里不带。
- **App**：
  - 连着主机、这台设备有“管理”权限时，“新建 Bot”建在主机上：选新岗位时先 `create_role`（id 由名字生成），再 `create_agent`，形态写进 `celestial_style`。
  - 日常权限、没连上、或主机太旧（回“请求格式错误”）时，照旧只建在本机。
  - 主机下发的形态并进星图；收到 `org_changed` 时换上新的岗位和员工。
  - 在 App 里改、删主机上的员工的界面放在第 ⑦ 项（三栏右栏“高级”页）。
- **控制台**：收到 `org_changed` 换上新的岗位和员工；没有新建、改、删的界面。
- 不加 `ip bench`：改组织是人偶尔做的事，不在热路径上。
- 测试：运行时（忙时拒绝停员工、改形态不用等、停掉后发消息和派活都找不到他、同一个 id 能再启动）；`/ws`（从配置文件启动：新建岗位和它的几种校验错误、新建员工并建好工作目录和几种错误、清掉形态、改名字、定时任务指着的员工删不掉、删 ip.yaml 里的员工、删掉后发不了消息、重启后照旧、ip.yaml 对不上时只用 ip.yaml；日常设备四个请求都被拒）；App（管理权限下新建 Bot 先建岗位再建员工、选已有岗位只建员工、不能指定工作目录、`org_changed` 换上列表和形态、旧主机退回本机）。都在假模型、假主机上。

### D-43 员工的任务进度和“要人看”的时间点 · 提议（backlog F-24）

背景：维护者 2026-11-27 提出，星图上每位员工头顶显示任务进度，并估出什么时候要人来看。当天定：分两步，第一步主机按历史推算，不改提示词、不多调模型；第二步员工自报计划，等第一步有了真实数据再定。算法见 [progress-design.md](progress-design.md)。

- **每一轮的记录**：新表 `turns`（迁移 0003）：`agent_id`、`role_id`、`thread_id`、`started_ms`、`finished_ms`、`steps`、`ok`、`cost_usd`、`error`（截到 300 字）。每一轮结束（成功或失败）记一行，在发 `turn_finished`、`turn_failed` 之前写好。不进事件日志，不自动清理。`approvals` 加一个按卡片对话找的表达式索引。
- **内存里的实时状态**：员工正在跑的一轮（对话、开始时刻、第几步，外部引擎看不到步数）和收件箱里排着的对话。只在内存里，重启后从空的开始。
- **估算**：一步是一次模型调用。基线按岗位：最近 30 天做完的任务（最多 50 个，至少 3 个才估）和最近 200 轮（至少 5 轮才估时间），60 秒内复用，这个岗位有任务做完时马上重算（F-27）。已经走了 `s` 步时，只看历史上比 `s` 长的样本估还剩几步（中位数和 80 分位），进度 = `s ÷ (s + 还剩)`，没做完时最多 0.95；时间 = 还剩几步 × 每步用时（这些轮次的总用时 ÷ 总步数；F-27 前是各轮“用时 ÷ 步数”的中位数）。同一位员工的事按“正在跑的、收件箱里排着的”顺序往后排。等同事的任务 = 子任务里最晚的做完 + 一轮的中位用时。在等人、受阻、停着的不估时间；有卡片在等人回答时，任务就算是受阻也按在等人算（F-27）。样本不够的字段为空，`basis` 写明为什么。
- **`list_progress`**：回复 `ProgressBoard { now_ms, agents: AgentProgress[], attention: AttentionPoint[] }`。
  - `AgentProgress { agent_id, phase, headline: Estimate | null, tasks: Estimate[] }`，`phase` 是 `idle`、`queued`、`working`、`waiting_human`、`waiting_colleague`、`blocked`、`stalled`、`failed` 之一，按员工 id 排。
  - `Estimate { scope: task | turn, thread_id, task_id, title, phase, started_ms, steps_done, steps_expected, fraction, eta_ms, eta_late_ms, samples, basis, baseline }`。
  - `AttentionPoint { kind, agent_id, role_id, task_id, thread_id, at_ms, late_ms, likelihood, text, baseline }`，`kind` 是 `question`、`review`、`blocked`、`failed`、`stalled`、`unassigned`、`overdue`、`due_risk`、`due`、`likely_question`、`result`、`reply`、`step_limit`、`budget` 之一，各自的条件见 progress-design.md 2.5。已经发生的 `at_ms` 是发生的时刻、`likelihood` 是 1；按速度外推的 `likelihood` 为空；预测的只列 24 小时以内的，可能性低于 0.2 的不列。`text` 不含时刻，由客户端按本地时区显示。清单按 `at_ms` 排，同一时刻可能性大的在前。
  - 冷启动（F-25，2026-11-30）：本岗位做完的任务不到 3 个、成功的轮次不到 5 个时，借同类岗位的历史粗估，任务样本和轮次样本分开借。先借同一种内置循环、同一个默认模型、`report_plan` 一样的岗位，不够再借同一种循环的全部岗位（外部引擎只有后一层），都只算有员工的岗位。借来的最晚时刻用 90 分位；`likely_question`、`step_limit` 只看本岗位的。`baseline` 是 `"role" | "same_model" | "same_kind" | null`，这一项用到的历史出自的最宽的一层；没估出来的、已经发生的、按花费速度外推的、完全按员工自报计划和这件事自己的速度算的为空。只加字段，旧客户端不认照旧显示；新客户端连旧主机时没有这个字段，按空处理。细节见 progress-design.md 第 7 节。
  - 权限：给 `daily`（只读）。
  - 和 D-41 一起：等验收（`pending_approval`）的任务算 `waiting_human`，`fraction` 是 1，不估时间；验收卡片（`task_completion`）列成 `review`；做完要验收的任务（`needs_approval`）不论谁派的，预计交回时都列 `result`。
- 不加推送事件：客户端收到 `turn_started`、`turn_finished`、`message`、`task_changed`、`approval_changed` 时防抖重拉，两次之间按 `now_ms` 和 `eta_ms` 自己往前推。
- App（F-24 ②）：连上时拉一次，收到上面这些事件和 `org_changed` 后隔 1 秒重拉，断线补发后也拉，没有事件时每分钟拉一次；主机回错（旧主机）就不再拉。星球头顶画进度条，气泡和员工面板里列依据，待办里列 `attention`（员工提问、验收卡片、受阻的任务、`unassigned` 里没有 `task_id` 的不列，桌面待办另外不列 `overdue`、`due`）。细节见 progress-design.md 第 4 节。
- 基准 `ip bench progress`：估一张 500 位员工、2000 个任务的表（中位数目标 10 毫秒），以及从存储取数据再估（50 位员工、200 个任务、2 万轮历史，p95 目标 30 毫秒；第一次现算基线目标 200 毫秒），接入 CI。每轮多写的一行算在 `ip bench agents` 里。
- 测试：存储（记录、按对话汇总、按岗位和员工取、费用、做完的任务、提问卡片的时刻）；估算（条件余量、样本、没有历史不估、进度不到 1、排队、委派和汇总回复、受阻、在问你、停着要过 2 分钟才列、等你分配、失败不和受阻重复、截止、步数上限、预算、24 小时以外不列、等验收不算停着）；运行时（真跑一轮后记下步数，进度表里任务停着）；`/ws`（日常设备能用、跑完一轮后记在主机上），都在假模型、假主机上。

### D-44 在线改岗位、删岗位 · 提议（backlog F-23 ⑦）

背景：App 桌面外壳的后端适配清单第 7 项。三栏右栏“高级”页和岗位页原来只能看，改模型、预算、说明要改 ip.yaml 重启。照 D-42 的做法补上岗位的改和删。

- **新请求**（要“管理”权限，D-31 不变）：
  - `update_role { role }`：给出整个岗位，按 id 整个替换（ip.yaml 里的岗位也行），校验和 `create_role` 一样（D-42：整份配置过一遍 ip.yaml 的校验）。回复改完的 `Role`，并推 `org_changed`。
  - `delete_role { role_id }`：ip.yaml 里的岗位也行。还有员工在这个岗位时回错误，列出这些员工；引擎、MCP 服务器、数据源、记忆、团队上下文、路由规则、定时任务还指着它时，整份校验不过，也回错误。回复 `null`，并推 `org_changed`。岗位的记忆和花费记录留着；删掉以后不能再往它派活。
- **重启员工**：员工手里拿着岗位定义的副本（模型、预算、说明），所以岗位改了要重启这个岗位的员工；他们有人在干活时回错误，不打断进行中的一轮（和 D-42 改员工一样）。
- **存储**：D-42 的 `org.console` 加 `removed_roles`（删掉的 ip.yaml 岗位）；改过的岗位照旧放在 `roles` 里按 id 替换 ip.yaml 的。删了再用同一个 id 新建时，从 `removed_roles` 里拿掉。运行时加 `remove_role`。
- **App**：这台设备有“管理”权限、主机认这些请求时（D-42 的判断）：
  - 三栏右栏“高级”页多出“编辑岗位”“编辑员工”。
  - 岗位页每个岗位有编辑按钮，没有员工的岗位还有删除按钮；员工的胶囊后面有小铅笔，用来编辑员工。
  - 岗位编辑框：显示名、职责、默认模型、升级模型、每日预算、做完要验收（D-41）、协调岗位（D-40）。整个岗位交给主机，主机拒了框不关，显示原因。
  - 员工编辑框：名字、岗位、星图形态（自动或九种之一），只发改了的字段；能删掉这位员工。删员工、删岗位都要先确认。
  - 只建在本机的 Bot 和它的岗位改不了。工具开关不在编辑框里：协议里的 `Agent` 不带 `tools`，App 不知道现在是开还是关。
- 不加 `ip bench`：改组织是人偶尔做的事。
- 测试：`/ws`（从配置文件启动：改 ip.yaml 里的岗位、员工都还在；三种校验错误不动；还有员工的岗位删不掉并列出员工；删没员工的 ip.yaml 岗位，之后不能往它派活；重启后照旧）；App（岗位页改岗位、整个岗位发出、填错预算不发、主机拒了框不关；改员工只发改了的字段、删员工、删没有员工的岗位都要确认；日常设备看不到入口；宽窗口“高级”页有两个入口、能打开岗位编辑框）。都在假模型、假主机上。

### D-45 员工自报计划 · 提议（backlog F-24 ④）

背景：D-43 第一步只按历史推算，不知道员工在做什么、接下来要不要问人。维护者 2026-11-28 定：开始做第二步，让员工自己报计划。细节见 [progress-design.md](progress-design.md) 第 5 节。

- **岗位开关**：`Role` 加 `report_plan`（`ip.yaml` 里写 `report_plan: true`），默认 false，是 false 时协议里不带（TS 里 `report_plan?: boolean`）。在线改岗位（D-44 `create_role`、`update_role`）照样带它。示例配置给研究员打开。
- **工具 `update_plan`**（开了的岗位才有，外部引擎经 `/mcp` 也拿得到）：参数照开源 Codex 的同名工具，`{ plan: [{ step, status: pending | in_progress | completed, needs_human? }], explanation? }`。整份计划每次整个换掉；1 到 12 步，一步最多 80 字（多的截掉），说明最多 300 字，同时两步 `in_progress`、空的步骤、空计划回错误。回复一句“计划已记下：做完 k/n 步，正在做……”。
- **存储**：新表 `plans`（迁移 0004），按对话一份：员工、步骤（JSONB）、说明、第一次的时刻、最后改的时刻、交过几次、第一次列的步数。不进事件日志。
- **新类型** `PlanStep { step, status: PlanStepStatus, needs_human? }`、`PlanStepStatus`（`ip-core`）。
- **进度表**（D-43 的 `list_progress`）：
  - `Estimate` 加 `plan: PlanStep[] | null`：员工自报的计划；计划不是这件事的负责人写的不算。
  - 有计划的任务：进度 =（做完的步数 + 正在做的算半步）÷ 总步数，最多 0.95；在时间轴上、至少做完一步时，`eta_ms` = 开始的时刻 + max(没做完的步数 × 每步用时 − 正在做的那一步已经花的时间, 四分之一步)，每步用时 = 做完最后一步那一刻的干活时间 ÷ 做完的步数（做完最后一步的时刻存在 `plans.done_ms`，迁移 0009；F-27 前是到现在的干活时间 ÷ 做完的步数），`eta_late_ms` 为空；其他情况时间照 D-43。`basis` 以“按员工自报的计划：……”开头。
  - 没挂任务的对话：只附上 `plan`，进度和时间照旧。
  - `AttentionKind` 加 `planned_question`：计划里第一个没做完、标了 `needs_human` 的步骤，时刻按上面的速度估（正在做的是现在），`likelihood` 为空，`late_ms` 为空。列了计划的任务就不再出 `likely_question`，不管标没标（F-27 前只有标了的才不出）；没列计划的，`likely_question` 可能性到 0.5 才列（F-27）。
  - `result`、`reply` 和等同事的任务，在子任务只有 `eta_ms` 时用它当最晚时刻往后算。
- 基准：`ip bench progress` 的输入里三分之一的任务带计划，目标不变。
- App：“手上的事”列出计划的每一步（打勾、在做、要你拍板），步数写“计划做完 k/n 步”；时间轴的 `planned_question` 标“员工自己说的”；改岗位的框里多一个“员工自报计划”的勾选，存着的不会在改别的设置时被丢掉。
- 测试：存储（第一次的时刻和步数留着、交过几次加一、不进事件日志）；工具（参数检查和整理；没开的岗位不给；交上的计划存下、进度表里用上）；估算（按计划的进度和速度、全做完时 0.95、别人写的不算、第一步没做完时照历史、要拍板的时间点和不再按历史猜、不在时间轴上只改进度、没挂任务的只附上计划）；App（解析、标签、气泡里的步骤、时间轴、改岗位不丢开关），都在假模型、假主机上。
- 真实模型：评测集 `rust/evals/plan-follow.yaml`（3 题），`gpt-6-luna` 跑 3 遍都是 3/3，合计约 0.004 美元：好几步的活先列计划、每做完一步交一次；要人定主题的活标出那一步并发了卡片；一问一答的不列。模型每次报计划都单独占一次模型调用，3 步的小活打开以后模型调用约 3.5 倍、花费约 2–3 倍。见 [记录](evals/2026-11-28-plan-follow/README.md)。

### D-46 在线改定时任务 · 提议（backlog F-23 ⑧）

背景：App 桌面外壳的后端适配清单第 8 项。定时任务原来只能看和立即运行一次，增删改、启停都要改 ip.yaml 重启。照 D-42 的做法补上。

- **新请求**（要“管理”权限，和 `list_schedules`、`run_schedule` 一样）：
  - `save_schedule { schedule }`：新建一条定时任务，或按 id 整个替换（ip.yaml 里的也行）。字段和 ip.yaml 的 `schedules` 一样。
  - `set_schedule_enabled { schedule_id, enabled }`：启用或停用。
  - `delete_schedule { schedule_id }`：ip.yaml 里的也行。已经发出的对话和上次运行的记录留着。
  - 三个请求都回复改完后的整张 `ScheduleView[]`。不推事件：定时任务页打开时自己拉，改完用回复里的表。
- **校验和 ip.yaml 一样**：改动和在线改组织放在同一份 `org.console` 里（加 `schedules`、`removed_schedules`），合并到 ip.yaml 后整份过一遍校验。cron、时区、消息、发给的岗位和员工照常检查；反过来，定时任务还指着的员工照旧删不掉（D-42）。不过就回错误，什么都不动。
- **立即生效**：定时任务表改成运行中可以替换。换表时带上还在的定时任务的上次运行记录，叫醒调度循环，按新表从现在起重算下次运行时间（不用等到下一分钟）。调度循环改成总是启动：原来没有定时任务时不启动，现在在线建的第一条也要能跑。服务停机期间错过的照旧不补跑。
- **启动时**：和 D-42 一样，合并后整份校验，不过就只用 ip.yaml。
- 只改定时任务时不推 `org_changed`（岗位和员工没变）。
- **App**：
  - “我”页 → 管理 → 定时任务：顶上“新建定时任务”，每条有启停开关和编辑按钮；没有定时任务时也能新建。
  - 编辑框：id（只在新建时填）、说明、cron、时区、消息、发给（按路由规则，或某个岗位；岗位里可指定员工或“当前最空闲的”）、用升级模型、启用。编辑时能删掉，删除要先确认。主机拒了框不关，显示原因。
  - 员工三栏窗口“概况”里属于这位员工的定时任务卡片：加启停开关和编辑按钮。
- **控制台**：定时任务表照旧只能看和立即运行，没有编辑界面。
- 不加 `ip bench`：改定时任务是人偶尔做的事；调度循环多等一个 `Notify`，每轮多比一次表的指针。
- 测试：`/ws`（从配置文件启动：新建并排上下次运行、五种校验错误不动、停用后没有下次运行、停用不存在的报错、定时任务指着的员工删不掉、删掉 ip.yaml 的定时任务后就能删、整个替换成按路由分派、重启后照旧；日常设备三个请求都被拒）；换表单元测试（带上还在的上次运行记录、按新 cron 从现在排、停用的没有下次、删掉的不在）；App（新建、缺字段不发、整条配置发出、换上主机回的表；主机拒了框不关；启停、删除要确认；员工面板卡片的启停）。都在假模型、假主机上。调度循环换表后真的按新时间触发没有专门的测试（cron 精度是分钟，测试要等一分钟）。

### D-47 星球重要度和模型端点排队 · 提议（backlog F-23 ④ 第一步）

背景：App 桌面外壳的后端适配清单第 4 项。星图上星球的大小是人给员工定的重要度（0..1），原来只存在本机，主机调度不看它。第一步只做不改花费的部分：重要度存在主机上；模型端点满了时按重要度排队；协调员看得到重要度。按重要度倾斜预算、换模型会改花费和质量，等维护者定。

- **重要度表**：照 D-40 的轨道表，整张表存在设置表的 `star_map.importance` 里，每项 `AgentImportance { agent_id, importance, updated_at_ms }`；没调过的员工不在表里。员工删掉后记录留着、不列出，同一个 id 加回来时还在。
- **新请求**（日常权限能用：和拖轨道一样是星图上的日常操作，只改先后、不多花钱）：
  - `list_agent_importance` → `AgentImportance[]`，按员工 id 排。
  - `set_agent_importance { agent_id, importance, updated_at_ms? }`：员工要存在；`importance` 在 0 到 1 之间；`updated_at_ms` 省略时用主机收到的时间，不能是负数。
  - `clear_agent_importance { agent_id }`：复位成没调过。
  - 这两个请求都回复改完后的整张表；表变了推 `agent_importance_changed { importance }`（整张表，各端直接换上）。
  - `list_resource_contention` → `ResourceContention[]`：现在有员工在排队的端点，App 连上时拉一次。
- **模型端点排队**：
  - 每个模型端点有并发上限（`endpoints.<名字>.max_concurrency`，默认 16），原来只在端点客户端里按先来后到排。现在运行时给每个端点一支同样大小的队伍，员工每次调模型（每一步，和压缩上下文）先拿一个位置，用完还回去。没满时直接过。
  - 满了时空出一个位置，按这个顺序放下一位：协调岗位的员工 → 已经等了 2 分钟的（之间先来后到，重要度低的不会一直等下去）→ 重要度高的（没调过的按 0.5）→ 先来后到。按空出位置那一刻的重要度算，排队中途调大马上生效。这一轮中途取消的，从队伍里拿掉。
  - App 按任务负荷算出来的“自动大小”主机不知道，排队时没调过的一律按 0.5。
  - 语义分派、记忆提炼调模型不经过队伍，照旧只受端点客户端的先来后到上限；外部引擎（Codex 等）不经过。
  - `ModelClient` 加 `max_concurrency()`（默认 `None`，不排队），OpenAI 兼容端点回配置的上限。
- **事件 `resource_contention { contention }`**：`ResourceContention { kind, endpoint, capacity, occurred_at_ms, summary, queue }`。`kind` 现在只有 `concurrency_cap`。`queue` 先列正在用的（`disposition: prioritized`），再按放行顺序列排队的（`queued`），各最多 32 位；`rank` 是真实名次（列不下的也算），`waiting_behind_agent_id` 是排在前面的那一位，`reason`、`summary` 直接给人看。有人开始等、被放行、不等了时各推一次，排完再推一次空 `queue`；重要度改了，有人排队的端点按新顺序再推一次。不进通知和推送。
- **协调员的同事名单**：协调岗位员工的系统提示词里，人调过重要度的同事后面写“重要度 N%”（取整到 10%，小改动不让前缀缓存失效），名单末尾一句说明重要度是什么。别的员工看不到。下一轮生效。
- **App**：
  - 连上时拉重要度表，换掉主机上员工的手动大小；滚轮停手 300 毫秒、或三栏左栏的 +/−/滑块松手后交给主机；收到 `agent_importance_changed` 跟着换，滚轮还在滚的那位不被盖掉；主机拒了就重拉。复位发 `clear_agent_importance`。只建在本机的 Bot、旧主机照旧只留在本机。
  - 连上时拉排队、之后收 `resource_contention`：天穹右上角（顶部进度条下方）显示主机写的一句话和排队先后（最多列 4 位），点一下打开排最前的员工；三栏窗口的重要度卡片里写“在排队：<端点> 满了，排第 N 位 · 原因”。
- **还没做**：预算紧张时按重要度保留升级模型、岗位预算用满的反馈，第二步做了，见 D-55；限流（429）、共享预算见底、共享工具争用这几种冲突的反馈。
- `ip bench gate`：没满时拿一次、还一次的中位数（目标 2 微秒，开发机约 50 纳秒）；上限 16、500 位员工抢位置时每放行一位的平均开销（目标 500 微秒，开发机约 70 微秒），接入 CI。
- 测试：队伍（没满不推事件；协调员 → 重要度 → 先来后到；按空出位置时的重要度；等太久的排前面；排队中途取消会离队、位置不漏；长队只列前 32 位但名次是真的）；运行时（真的员工、假模型同时只接一个请求：放行顺序是先到的、协调员、90%、没调过、10%，排完推空队伍；协调员的名单里有重要度，别人的没有）；`/ws`（日常设备能调、五种校验错误不动、推给别的连接、重启后还在、删掉的员工不列、复位）；App（连上换表、滚轮停手后才发、滚的时候不被盖掉、别的设备调了跟着换、主机拒了重拉、复位；旧主机只留在本机；排队提示条和重要度卡片；反馈端口按来源替换）。都在假模型、假主机上；没在真的模型端点打满时看过。

### D-48 小组进程卷帘的日程和任务补全 · 提议（backlog F-23 ⑫⑯）

背景：App 桌面外壳顶部的进度条和「小组进程」下拉卷帘（PR #85）要列今日日程、每条例行的历史用时、受阻了多久，适配清单第 12、16 项。

- **日常权限能看定时任务表**：`list_schedules` 加进 D-31 的日常清单（只读）；`run_schedule` 和 D-46 的三个改动请求仍只给管理。
- **运行记录**：每条定时任务存最近 20 次运行（`settings` 的 `schedule.runs.<id>`，新的在前），不再只存上次一条。旧版本的 `schedule.last.<id>` 读不到新记录时读它。
- **`LastRun` 加两项**（都可以不带）：
  - `duration_ms`：这次运行用了多久，从触发到这段对话里最后一轮做完，按 `turns` 表现算、不存。失败的、还在跑的、还没跑过一轮的不带。员工后来又被叫回这段对话（比如委派的任务回报了），时长跟着变长。
  - `running: true`：这段对话还有轮次在跑或排队。
- **`ScheduleView` 加两项**（都可以不带，旧主机回的表新 App 照样能解析）：
  - `avg_duration_ms`：最近 20 次里成功、已做完的那几次用时的中位数（名字照清单叫 avg，算的是中位数，免得一次特别慢的拉偏）。
  - `today_runs`：今天的运行，新的在前；“今天”按这条定时任务自己的 `utc_offset` 算。
- **进度表标出定时任务**：`Estimate` 加 `schedule_id`（可以不带）。运行时不知道定时任务，`list_progress` 回复前由服务端按运行记录把定时任务开的对话标上。App 据此把例行的航迹画成金色。和清单的建议不同：没有让定时任务触发时自动建 `Task(schedule_id)`。那样员工收到的就不是原来那条消息而是任务说明，还得记得把任务设成 done，不设就一直挂着；定时任务开的对话本来就以“这一轮”出现在进度表里，标上 id 就够卷帘用了。
- **`Task.blocked_since_ms`**：任务变成 blocked 时主机写上，一直受阻不变（改标题、截止时间、结果都不动它），解除受阻时清掉；没受阻时不带。进度表“任务受阻”时间点改用它（没有时照旧用 `updated_at_ms`）。
- **`update_task` 加 `title`、`due_ms`、`clear_due`**：人在任务页改标题（去掉首尾空白，空的报错）、设或清截止时间；`due_ms` 和 `clear_due` 一起给时报错。员工的 `update_task` 工具不加这几项。等验收的任务照旧不能改（D-41）。
- **没做的**：`Role.squad_name` 和进度表里的小兵一项后来在 D-60 做了；员工自报步骤已由 D-45 的 `update_plan` 做了。
- 不加 `ip bench`：`list_schedules` 是打开卷帘时拉一次，多一次按对话查轮次合计；`list_progress` 多一次按对话查表。
- 测试：`/ws`（立即运行一次、等这一轮做完后有用时、中位数、今天一条、存在 `schedule.runs.*`；日常设备能 `list_schedules`、不能 `run_schedule`；任务变受阻有 `blocked_since_ms`、改标题和截止时间不变、解除时清掉、清截止时间、空标题和 `due_ms` 加 `clear_due` 报错）；单元测试（用时、运行中、失败的不算中位数、东八区和 UTC 的“今天”、零点和中位数）。都在假模型、假主机上。`list_progress` 里标 `schedule_id` 没有专门的测试（要卡在一轮跑到一半时去拉）。


### D-49 叫停员工手上的工作 · 提议（backlog F-23 ⑬）

背景：App 桌面外壳的后端适配清单第 13 项。员工一轮开始后，人没法让他停：模型流、工具调用、外部引擎子进程都要等它自己结束，收件箱里排着的也会接着做。小兵的“暂停”和组长的“全停麾下小兵”（第 11 项）也要用到这一步。

- **新请求 `stop_agent { agent_id, author? }`**（日常权限能用：只停、不多花钱，日常设备随时能喊停）。回复 `StopOutcome { running, queued }`：叫停时正在做的那一轮的对话（空闲时为空），和排着还没开始的对话。员工手上没活时什么都不做、不推事件。
- **停什么**：
  - 正在做的这一轮马上停：这一轮的 future 被丢掉，模型的流式请求随之断开，进行中的工具调用丢弃（shell 命令本来就 `kill_on_drop`）。
  - 外部引擎（Codex、Claude Code）：原来只在超时时整组终止进程，被叫停时只会杀掉直接起的那个进程、它起的子进程还在。现在这一轮被丢掉时整组终止（`SIGKILL` 给进程组）。正常退出时不动。
  - 收件箱里排着的、还没开始的工作清掉（这批剩下的和收件箱里已经到了的）。叫停之后来的消息照常处理，员工不停止。
- **停下以后**：
  - 这一轮照样在 `turns` 表记一行，`ok = false`、`error = "被 <谁> 叫停"`、步数是停下时走到的步数，费用记 0（已经花掉的 token 在这一轮里没法拿回来，不另记）。
  - 对话里留一句系统消息（新的 `Notice::TurnCancelled`）：“<谁> 叫停了 <员工> 的这轮工作。”绑定了外部渠道的对话（Slack）和 `turn_failed` 一样发过去。
  - 推事件 `turn_cancelled { agent_id, thread_id, by, dropped }`；叫停的这一轮不再有 `turn_finished`、`turn_failed`，通知里也不再提醒“回复了”。只清掉了排队的（这一轮还没开始）时，`thread_id` 是第一个清掉的对话。
  - 任务的状态不动：人叫停是人的决定，要改成受阻还是取消，人在任务页改。
- **竞态**：一批工作做完的那一刻来的叫停不会留到下一批，免得把新来的活误停。
- **App**：收到 `turn_cancelled` 时去掉“正在处理”和打到一半的回复，对话页提示“<谁> 叫停了 <员工> 的这轮工作”。叫停按钮、小兵面板的暂停和全停还没接，留给前端。
- **没做的**：清单里的 `pause_sub_agent`、`resume_sub_agent`、`stop_sub_agent`、`cascade_sub_agents` 跟第 11 项（执行小兵）一起做，见 D-57（对所有员工都能用的 `pause_agent`、`resume_agent`，`stop_agent` 加 `cascade`）；单兵失败不拖垮同组，现在每位员工本来就是各自的任务。
- 不加 `ip bench`：每一轮多等一个 `watch` 通道的变更，没有新的热路径。`ip bench agents` 照旧要过。
- 测试：运行时（假模型每片等 300 毫秒：空闲时叫停什么都不做、叫停不存在的员工报错；在做的那一轮停下、排着的清掉、`turn_cancelled` 带上清掉的对话、对话里留一句、记一行不成功的轮次、实时状态清空，之后来的消息照常做完）；外部引擎（假 Codex 起一个 `sleep 30` 子进程，叫停后子进程也被终止；去掉整组终止时这个测试失败）；`/ws`（日常设备能 `stop_agent`）。都在假模型、假引擎上。

### D-50 组长麾下的执行小兵：组织字段和隔离 · 提议（backlog F-23 ⑪ 第一步）

背景：App 桌面外壳的后端适配清单第 11 项，方案见 `docs/ip/sub-agents-design.md`（维护者 2026-11-28 定了第 7 节六个问题）。这一步只做组织字段、换模型和隔离，不改派活的流程、不多花钱；对话列表、暂停和级联全停、临时小兵是后面三步。

- **小兵就是一位员工**：`Agent` 多几项，都可以不带，不带时不出现在协议里（旧主机、旧 App 照旧）：
  - `lead?: AgentId`：归哪位组长管。有值的是小兵。
  - `lifecycle?: "persistent" | "ephemeral"`（新类型 `Lifecycle`）：常驻时不写。临时小兵做完收起是第 4 步，见 D-59。
  - `specialty?`：专项职责，写进小兵的系统提示词（岗位说明、员工身份后面）。
  - `charm_style?`（`crescent`、`starlet`、`comet`、`cloud`）、`charm_tone?`（`stone`、`gold`）：石雕形态和材质，只给 App 画图用。
  - `model?`：换掉岗位的默认模型，写法和岗位的一样（`<端点>/<模型>`）。方案表里写的是 `ModelSlot`，实现成只换默认模型的字符串：升级模型照旧用岗位的（方案第 2 节）。
- **校验**（ip.yaml 的员工配置能写这几项，在线建的照 D-42 存进 `org.console`，都整份过 `Config::validate`）：
  - `lead` 指着的员工要存在、不能是小兵（只有两层）、不能是协调员；小兵的岗位要和组长一样。
  - 没写 `lead` 的员工不能写 `lifecycle: ephemeral`、`specialty`、`charm_style`、`charm_tone`、`model`。
  - `model` 的端点要在 `endpoints` 里；岗位设了日预算时要有价格；岗位用外部引擎时不能换。
  - 删组长时还有小兵就拒绝（“麾下还有小兵：…，先把他们删掉”）；组长还有小兵时也不能换岗位。
- **请求**（都要“管理”权限）：
  - `create_agent` 多 `lead`、`lifecycle`、`specialty`、`charm_style`、`charm_tone`、`model`。带 `lead` 就是给组长编小兵，不另加 `create_sub_agent`。
  - `update_agent` 多 `lifecycle`、`specialty`、`charm_style`、`charm_tone`、`model`，字符串给空的是清掉。改 `lifecycle`、`specialty`、`model` 要重启这个员工（他在干活时回错误），只改石雕不用。不能改 `lead`：换组长是删了重建。
  - `delete_agent` 照旧删小兵；对话、任务、记录留着。
  - 建、改、删照旧推 `org_changed`（整张员工表，小兵在里面），不加新事件。
- **隔离**（运行时）：
  - “岗位里最空闲的员工”（路由派人、语义分派、人在审批卡片上选岗位、定时任务只写岗位时）不挑小兵。路由规则 `to.agent` 指着小兵时报错。定时任务直接写了小兵的照旧（是人定的）。
  - 同事名单：别人的系统提示词里不列小兵。组长的名单后面单列“# 你麾下的小兵”（带专项职责）。小兵的名单只有“# 你的组长”，系统提示词里写明他是谁麾下的小兵、只接组长和人派的活、不能派活给同事。
  - 派活：`create_task` 和 `update_task` 换负责人时，负责人是小兵的，只有他的组长和人能派，别的员工报错；小兵自己不能把任务派给员工（只写岗位、不写负责人的可以建）。
  - 小兵调模型时用自己的 `model`，没写用岗位的；升级模型用岗位的。花的钱照旧记在岗位上，岗位日预算全岗位共用。
- **App**：主机员工表里带 `lead` 的不画成行星，合进组长麾下的小兵（本机的状态、步骤留着）。连着主机、有“管理”权限、组长在主机上时，组长面板里建、改（名字、专项、石雕、常驻临时、模型）、删小兵走上面三个请求；主机拒绝时本机退回去、弹一条提示。插话、暂停、全停还只在本机，第 2、3 步接。
- 不加 `ip bench`：名单多一次过滤、派活多一次查表，没有新的热路径。`ip bench agents` 照旧要过。
- 测试：配置校验（两层、同岗位、协调员、只有小兵能写的几项、石雕取值、模型端点）；`/ws`（带 `lead` 建、改石雕和专项、清掉模型、组长有小兵时删不掉也换不了岗位、先删小兵再删组长）；运行时（最空闲的员工不挑小兵；只有组长和人能派活给小兵、别的员工建任务和转派都报错；小兵派活给员工报错；小兵用自己的模型、提示词里有组长和专项、没有同事名单；组长名单单列小兵、别人看不到）；App（假主机：员工表拆开、建改删的请求、只改状态不发、主机拒绝时退回）。都在假模型、假主机上。
### D-51 聊天附件 · 提议（backlog F-23 ⑥ 第一步）

背景：App 桌面外壳的后端适配清单第 6 项。App 输入框左下角的 `+` 原来是灰的。第一步：人能在 App 里随消息发文件；文字文件和图片交给员工的模型，别的文件只告诉模型有这个文件。

- **上传走 `/ws`**：不另开 HTTP 上传端点，和别的请求一样带着设备令牌、按设备权限检查；日常权限能用，和 `send` 一样。适配清单建议的是 `POST /attachments`；走 `/ws` 少一处鉴权代码，代价是内容要编成 base64（大三分之一）。单个附件最大 8 MiB，编码后在 `/ws` 一帧 16 MiB 的上限以内。
  - `upload_attachment { name, data_base64, author? }` → `Attachment { id, name, mime, bytes }`：
    - 主机按内容认类型，不收客户端说的类型：PNG、JPEG、GIF、WebP 看文件头，PDF 看 `%PDF-`；UTF-8、没有 NUL 的当文字，扩展名只用来细分 `text/markdown`、`text/csv`、`application/json`；其余是 `application/octet-stream`。
    - 文件名去掉路径和控制字符，最多 120 个字。
    - 空文件、超过 8 MiB、base64 不对的不存。
    - 设备连上时 `author` 换成设备名，记成上传的人。
  - `read_attachment { attachment_id }` → `AttachmentData { attachment, data_base64 }`。
  - `send` 加 `attachments?: AttachmentId[]`：最多 8 个，重复的只算一次，有一个找不到就整条不发；带了附件时 `text` 可以为空。
- **存储**：新表 `attachments`（迁移 0005）：id、名字、类型、大小、sha256、内容（`bytea`）、上传时间、上传的人。事件日志只记说明，不记内容。上传了没发出去的也留着；现在没有删除。
- **消息**：`Body::Text` 加 `attachments?: Attachment[]`，只是说明；没有附件时不写这一项，旧消息照旧能读。全文搜索只看文字。
- **交给模型**：
  - 每一轮取这一轮要用的附件内容（摘要之后的消息里的），一轮里取过的不重取；没有附件时不查库。
  - 文字附件：内容接在这条 user 消息后面，每个最多 2 万字，多的写一句还剩多少。
  - 图片：端点在 ip.yaml 写了 `images: true`（默认不开）时，把最近的图（最多 8 张、加起来不超过 16 MiB）附在消息上：Chat Completions 是 `image_url` 段，Responses 是 `input_image`，都用 `data:` 地址。更早的图、端点不能看图时只写一句说明。`ModelClient` 加 `accepts_images()`。
  - 别的文件（PDF 等）：只写一句“有这个文件，交不给你看”。
  - 外部引擎（Codex 等）、压缩上下文、记忆提炼用的纯文本记录：只写附件名、类型和大小。
- **App**：
  - 输入框左下角 `+` 连上主机就能点，弹系统的选文件框，可以多选。新依赖 `file_selector`（官方插件，BSD-3-Clause）；macOS 的 App 在沙盒里，两个 entitlements 加了 `com.apple.security.files.user-selected.read-only`。
  - 选到就上传。输入框上方列待发的附件：在传、传好了（名字和大小）、没传上去（原因），都能去掉。太大、超出 8 个的不传。
  - 发消息时带上传好的；只带附件、不写字也能发；发出去后从输入框里清掉，没传上去的留着。
  - 消息里：图片显示缩略图（内容取一次，点开看大图），别的显示名字和大小。
  - 旧主机不认 `upload_attachment`：上传那一步报错，附件留在输入框里写着原因。
- **还没做**：PDF、Word 转成文字（第二步做了，见 D-56）；把附件放进员工的工作目录给工具用、外部引擎拿到附件（第二步做了，见 D-58）；Slack 渠道收发文件；控制台（`rust/web`）上传附件（显示做了：消息下面列出文件名、类型、大小，点了才经 `read_attachment` 取，图片能预览、都能下载，2026-11-29）；删除附件（第二步做了，见 D-61）。
- 不加 `ip bench`：上传是人偶尔做的事；员工每一轮只在有附件时多查一次库。
- 测试：
  - 主机：认类型、去路径（单元测试）；存储（存、读、同一个 id 不能存两次，消息里只留引用，没有附件时不写这一项）；`/ws`（日常设备上传图片和文字、读回来一样、三种不合规的不存、找不到的读不了、只带附件的消息能发且重复的只算一次、找不到的附件、超过 8 个、空消息都不发）。
  - 交给模型：文字附件写进消息、太长的截掉；能看图时只附最近 8 张、不能看图时一张都不取只写说明；别的文件和读不出来的写说明；纯文本记录里写附件名；真的一轮里能看图和不能看图的假模型各收到什么；Chat Completions 和 Responses 的图片格式。
  - App（假主机）：选文件就上传、太大的不传、去掉没传上去的、发出去带上传好的并清掉、消息里显示缩略图和文件名；只带附件也能发、主机拒了的不带；没附件没字不发。
  - 都在假模型、假主机上；没在真的能看图的模型上试过。

### D-52 补齐推送事件：费用、报告、定时任务 · 提议（backlog F-23 ⑩）

背景：App 桌面外壳的后端适配清单第 10 项。App 原来在每一轮结束后隔一会儿重拉费用（`spend_today`）和报告（`list_reports`），定时任务改了、跑了不知道。轮次叫停的 `turn_cancelled` 已在 D-49，小兵的事件随第 11 项。

- **`spend_changed { spend: SpendToday }`**：和 `spend_today` 一样的整张表。每一轮结束（`turn_finished`、`turn_failed`，叫停的一轮在 `turn_cancelled`）之前推，语义分派用了 token 或花了钱之后也推。账本在内存里，推一次不查库。
- **`reports_changed { agent_id, reports: ReportInfo[] }`**：员工的一轮结束（含失败、叫停）后，主机列一遍这位员工 `reports/` 下的报告，和上次看到的不一样才推（第一次看到时有报告就推）；`reports` 是他现在的全部报告，和 `list_reports { agent_id }` 一样。没有工作目录的员工不推。主机跟不上事件时漏掉的那几轮不补，下一轮结束时再比。`ReportInfo` 挪到运行时里定义，协议不变。
- **`schedules_changed`**：定时任务新建、改了、启停、删了（D-46），或者跑了一次之后推。不带内容：定时任务表要现算（用时要查库），各端自己重拉 `list_schedules`。
- 三个事件都不进通知和推送，按 D-29 编号、断线补发。
- **App**：
  - 收到 `spend_changed` 换上费用，收到 `reports_changed` 换掉这位员工的报告（别的员工的留着）。收到过其中一个就知道这台主机会推，之后一轮结束时不再重拉；旧主机不推，照旧重拉。换主机、重连时重来。
  - 收到 `schedules_changed`：管理设备隔 0.3 秒重拉定时任务表，连着来的合并成一次；日常设备照旧不拉。
- 不加 `ip bench`：每一轮多推一个小事件；报告只在一轮结束后列一次目录（`ip bench agents` 里的员工没有工作目录，不列）。
- 测试：`/ws`（一轮结束时费用先于 `turn_finished`、带着这一轮的 token；第一次看到就推报告；多了一份报告后推两份；报告没变不推；定时任务跑了一次推 `schedules_changed`）；App（推了就换上、不再重拉，别的员工的报告留着；旧主机照旧重拉；管理设备收到定时任务事件合并重拉一次，日常设备不拉）。都在假模型、假主机上。

### D-53 按员工记账、只读的模型槽列表、员工的能力 · 提议（backlog F-23 ⑭）

背景：App 桌面外壳的后端适配清单第 14 项。费用和 token 只按岗位记，同一个岗位的几位员工、组长麾下的小兵分不出各花了多少（小兵右栏只能显示本地估的 token）；新建 Bot、改岗位的表单只能手填 `<端点>/<模型>`，拼错了被校验拒掉；列员工时看不出他有没有工具、外部引擎和 MCP 服务器。

- **按员工记账**：`SpendToday` 加 `by_agent: { 员工 id → AgentSpend { usd, tokens: Usage } }`。
  - 每一轮做完或失败时，把这一轮的费用和 token 记到这位员工名下，小兵也一样；存在设置表的 `agents.<日期>` 里，重启后接着累计，按 UTC 自然日换日。
  - 只用来显示，不参与预算判断，预算照旧按岗位算（D-50：小兵花的钱记在岗位上）。
  - 有两种钱只记在岗位上，所以一个岗位的员工加起来可能比 `roles` 里的少：岗位记忆的提炼（不归哪位员工）；叫停的一轮（D-49）停之前花的（每次调用模型时已经记在岗位上，这一轮的 token 本来也没记进岗位的 `tokens`）。
  - 今天还没干过活的员工不列；一个都没有时整项不带，旧主机也不带，App 两种都按“没有”处理。`spend_changed`（D-52）带的是同一张表。
- **`list_model_slots`** → `ModelEndpoint[]`，管理权限（只有管理设备的表单用）：
  - `ModelEndpoint { name, images, max_concurrency?, models: ModelSlotInfo[] }`：端点名、能不能看图（D-51 的 `images`）、同时几个请求（ip.yaml 没写时是端点的默认值）。按名字排。
  - `ModelSlotInfo { model, priced, roles, agents }`：完整模型名 `<端点>/<模型>`、配没配价格（设了预算的岗位只能用配了价格的）、拿它做默认或升级模型的岗位、换成它的小兵。模型取配了价格的和岗位、小兵现在用着的。
  - **不带**端点地址（可能带内网主机名或写进地址里的凭据）、读 API key 的环境变量名，更不带 key 本身。
- **`Agent` 加三个只读字段**：`tools_enabled`（有没有 shell 和文件工具）、`engine_kind`（每一轮交给哪种外部引擎，如 `codex`）、`mcp_servers`（他的岗位能用的外部 MCP 服务器名，连没连上都算，按名字排）。
  - 主机列员工时（`list_agents`、`org_changed`）按他实际拿到的填，ip.yaml、存下的组织和请求里带进来的值会被换掉。
  - 没有的不带（`false`、空、没有引擎），旧主机也不带。
  - MCP 服务器名列的时候现算，后台重连刚接上的也算上（`McpHub::servers_for`）。
- **App**：
  - 管理设备连上时拉模型槽，组织变了（`org_changed`）重拉；日常设备、旧主机不拉。
  - 改岗位、新建 Bot 的新岗位、建小兵的模型输入框旁边多一个“从主机配的模型里挑”，列出端点、模型、配没配价格、谁在用，选了填进去；主机没给列表时不显示，照旧手填。
  - 员工面板的“模型与算力”加“本人今天花费”“本人今天 token”和“能力”，主机没给时不显示；小兵右栏有主机的账时显示今天用的 token 和花费，没有时照旧显示本地估算。
- 不加 `ip bench`：每一轮结束时多写一项设置（和岗位 token 一样）；列员工时每人多读一次 MCP 服务器表。`ip bench agents` 照旧通过。
- 测试：运行时（同一岗位两位员工各记各的、岗位是两人加起来、重启后接着累计；提炼不归员工；列员工时带上实际的工具箱、引擎、按岗位过滤的 MCP 服务器，配置里写的不算，改星图形态不丢）；`ip-mcp`（`servers_for` 按岗位列连上的和没连上的）；`/ws`（从真的 ip.yaml 起主机，模型槽按端点归好、配没配价格和谁在用都对，回复里没有地址、环境变量名和值；`list_agents` 带 `tools_enabled`；`spend_changed` 带这位员工的账；日常设备不能用 `list_model_slots`）；App（管理设备拉、编辑岗位和新建 Bot 能挑、组织变了重拉；日常设备和旧主机不拉、没有挑选按钮；员工面板显示本人的账和能力；解析新旧主机的回复）。都在假模型、假主机上。

### D-54 对话列表分来源、不被小兵淹没，小兵插话 · 提议（backlog F-23 ⑪ 第二步）

背景：方案 `docs/ip/sub-agents-design.md` 3.5 节和第 5 节第 2 步。小兵做任务开的对话会出现在 `list_threads` 里，把 App 的历史列表冲掉；小兵面板要看他自己的对话、插话只进他的对话。

- **`ThreadSummary.kind`**（新类型 `ThreadKind`，旧主机没有这一项）：
  - `direct`：人发起的，或渠道里来的。
  - `task`：某个任务的 `thread_id` 是它（任务的执行对话）。
  - `schedule`：定时任务开的（按定时任务表里记的最近 20 次运行认）。
  - `sub_agent`：最后回复的是组长麾下的小兵（D-50）。几种都占时按 `sub_agent` → `schedule` → `task` 取。
- **`list_threads` 多两项**（日常权限）：
  - 默认不带最后回复的是小兵的对话；`include_sub_agents: true` 时带上。
  - `agent_id`：只要最后回复的是这位员工的（小兵也行），小兵面板拉自己的对话用。
  - 都在查询里筛，筛完再取前 `limit` 个，不会因为小兵的对话多就少给。
- **存储**：是不是任务对话在查询里算（`EXISTS` 查任务 JSON 的 `thread_id`），走迁移 0006 的表达式索引 `tasks_by_thread`（清单第 15 项，backlog F-23 ⑮ 已建）。没建清单第 15 项说的 `threads.kind` 列：现在算得出来，等 `list_threads` 真慢了再加。
- **插话**：不加 `steer_sub_agent`。App 用现有的 `send { agent_id, thread_id }` 发到小兵最近的对话（`list_threads { agent_id, limit: 1 }`），没有就开新对话。话只进小兵的对话，不进组长的主对话。
- **App**：小兵面板打开时、小兵这一轮结束（`turn_finished`）时，拉他最近的对话，把人说的话、小兵的回复、工具调用换成面板上的步骤，当前动作是小兵最后一句回复。插话走上面的 `send`，主机拒绝时退回、弹提示。历史列表照旧调 `list_threads`，主机已经不带小兵的对话。
- 不加 `ip bench`：对话列表多一次子查询（走迁移 0006 的索引），不在热路径上。
- 测试：`/ws`（人发起的、任务的、小兵的对话各一个：默认列表不带小兵的、`include_sub_agents` 带上、`agent_id` 只给小兵的，`kind` 都对；定时任务开的对话标 `schedule`）；App（假主机：从主机拉小兵的步骤、插话发到小兵最近的对话）。都在假模型、假主机上。

### D-55 按重要度倾斜预算、岗位预算用满的反馈 · 提议（backlog F-23 ④ 第二步）

背景：App 桌面外壳的后端适配清单第 4 项第二步，D-47 留下的“会改花费和质量”的那部分。维护者 2026-11-29 定：岗位今天花到每日预算的 80% 算紧张；紧张时只有协调员和重要度不低于 70% 的员工保留升级模型；不加全队共享预算；冲突反馈这次只加“岗位预算用满”。

- **预算紧张时的升级模型**：
  - 路由规则把一条消息标成“难题升级”（`escalate: true`）时，这一轮原来总用岗位的 `model.escalate`。
  - 现在先看岗位的每日预算：没设预算、或今天还没用到预算的 80%（`TIGHT_SHARE`）时照旧；用到了就算紧张，只有协调岗位的员工和人调的重要度不低于 70%（`KEEP_ESCALATE_IMPORTANCE`）的员工还用升级模型，其余这一轮退回默认模型（小兵换过默认模型的用他自己的）。
  - 没调过重要度的按 50% 算，所以紧张时会退回默认模型。重要度按一轮开始那一刻的算，一轮之内不换模型。
  - 只在主机日志里记一条“岗位预算紧张，这一轮退回默认模型”，不推冲突反馈（维护者这次没选）。
  - 没要升级的轮次、外部引擎的轮次不受影响。
- **岗位预算用满的反馈**：
  - 员工的一步被岗位预算拒了（已用 ≥ `budget_per_day_usd`，这一轮照旧以 `turn_failed` 结束），主机第一次看到时推 `resource_contention`：
    - `kind: role_budget_cap`；`endpoint` 放岗位 id（App 拿它区分来源）；`capacity` 是 0；`occurred_at_ms` 是用满的时刻；
    - `queue` 列这个岗位的员工（含小兵），`disposition: paused`（新的值），重要度高的在前，`reason` 写“岗位今天的预算用满了，UTC 0 点后恢复”；
    - `summary` 写岗位名、已用、上限、UTC 0 点后恢复、急用可以调高预算；
    - 新的可选字段 `budget: RoleBudget { role_id, spent_usd, limit_usd }`，别的种类不带。
  - 同一个岗位同一天只推一次；人调了重要度时按新的先后再推一次。
  - 预算又够用时推一次空的 `queue` 清掉：这个岗位又有员工能调模型了、岗位改了或删了（在线调高、去掉预算，D-44）、或者换了一天（UTC 0 点主机自己查一次）。
  - `list_resource_contention` 也带上现在用满的岗位，排在模型端点的后面。
  - 记忆提炼在预算不够时自己让开，不算用满。
- **重要度还是日常权限**（维护者 2026-11-29 定，适配清单第 16 项）：有了这一条，日常设备调星球大小会影响预算紧张时谁保留升级模型，但花费总量仍被岗位的每日预算封顶，不会多花，所以 D-47 的三个请求照旧给日常设备。
- **App**：
  - 认 `role_budget_cap` 和 `paused`。来源按种类分开：模型端点照旧用端点名，别的种类前面加上种类，同名的端点和岗位各算各的。
  - 天穹右上角的提示条写主机那句话和“停着：<员工>”，点一下打开第一位；员工三栏窗口的重要度卡片写“停着：<原因>”。
- 不加 `ip bench`：要升级的一轮开始时多查一次账本（内存里，换日后第一次除外）；员工每一步查预算时多看一个计数，没有用满的岗位时不拿锁。`ip bench agents`、`gate` 照旧通过。
- 还没做：全队共享预算、共享工具争用的反馈。模型限流（429）和“退回默认模型”的反馈后来在 D-62 做了。
- 测试：运行时（紧张线和谁保留升级模型的边界；真的员工、假模型：前 8 轮都用升级模型，过了紧张线没调过重要度的退回默认模型、重要度 90% 的保留；用满时这一轮不调模型、推一次 `role_budget_cap`、员工都停着且重要度高的在前、`list_resource_contention` 拉得到、再有人被拒不重复推、调了重要度按新先后再推、调高预算后推空队伍；前一天记下的用满到今天查时清掉）；App（提示条和重要度卡片显示停着、和同名的模型端点各算各的、推空队伍后收起）。都在假模型、假主机上。

### D-56 PDF、Word 附件转成文字 · 提议（backlog F-23 ⑥ 第二步）

背景：App 桌面外壳的后端适配清单第 6 项第二步。D-51 以后人发的 PDF、Word 只告诉模型“有这个文件”。维护者 2026-11-29 定：第二步先做 PDF、Word 转文字和附件放进员工工作目录（各一个 PR，这是第一个），用纯 Rust 的依赖。

- **哪些文件**：
  - PDF（文件头 `%PDF-`）；
  - Word 2007 以后的 docx：zip 包，里面有 `word/document.xml`。主机按内容认，新的类型 `application/vnd.openxmlformats-officedocument.wordprocessingml.document`。
  - 旧的 .doc、表格、幻灯片不转；扫描版 PDF 没有文字层，转不出字。
- **上传时转一次**（`upload_attachment`）：
  - 转出来的文字去掉多余空行、最多留 50 万字，和附件一起存进 `attachments` 表新加的 `text` 列（迁移 0007）；
  - 转不出字的照样存，`text` 为空。这个版本以前上传的 PDF 也是空的，不补转；
  - 上传的回复不变，不带文字。
- **在子进程里转**：
  - 解析别人发来的文件可能出错，解析库遇到坏文件还可能 panic。release 版是 `panic = "abort"`，在主机进程里 panic 会让整个主机退出，而日常设备就能上传。
  - 所以 `ip serve` 把内容从 stdin 交给 `ip attachment-text <类型>`（同一个程序的隐藏子命令），从 stdout 读文字。
  - Linux 子进程给自己限 1 GiB 地址空间和 30 秒 CPU，macOS 只限 CPU。Windows 主机先挂起子进程，加入每进程限制 1 GiB 提交内存的 Job Object 后才恢复执行，设置失败不发送附件。各平台主机最多等 30 秒，超时就杀掉。崩溃、超时或设置失败只算没转出字。
  - docx 的正文最多解压 32 MiB，挡住解压炸弹。
  - 测试和嵌入用时（没调 `use_subprocess`）在本进程的阻塞线程里转。
- **依赖**（都是纯 Rust，许可在 `deny.toml` 的允许范围里）：
  - PDF 用 `lopdf`（MIT，关掉默认功能），docx 用 `zip`（MIT，只开 deflate）和 `roxmltree`（MIT/Apache-2.0）。
  - 原打算用 `pdf-extract`：试了不嵌字体、用 PDF 预置中文字体的文件，它会 panic，`lopdf` 自带的转文字能转对，就直接用它（`pdf-extract` 本来就建在它上面）。
  - `nix` 多开 `resource` 功能，给子进程限资源。
- **交给模型**：
  - 员工的每一轮取摘要之后的 PDF、Word 转出来的文字（`attachment_texts`，一轮里不重取，没转出字的查一次就记下），当文字附件写进 user 消息；
  - 写成 `----- 附件「季报.pdf」（PDF，2 KB，转成了文字）开始 -----`，和文字附件一样每个最多 2 万字；
  - 没转出字的写“没能转出文字（可能是扫描件、加密的或者坏了），只知道有这个文件”；
  - 压缩上下文、外部引擎用的纯文本记录里写“PDF”“Word 文档”。外部引擎拿到附件内容是下一个 PR（附件放进工作目录）。
- 不加 `ip bench`：转文字只在上传时做一次；员工的一轮只在对话里有 PDF、Word 时多查一次库。
- 测试：转文字（英文 PDF、嵌入中文字体的 PDF、预置中文字体的 PDF、docx 的段落和表格，坏文件只报错不崩，空行和长度）；子进程（编好的 `ip` 跑隐藏子命令，坏文件退出码非 0、不出现在帮助里；主机起子进程拿到文字，失败只算没转出字）；存储（带文字存、按 id 取，NUL 换掉）；`/ws`（日常设备上传 PDF、docx，按内容认类型，存下文字，坏的照样存）；交给模型（转出来的文字写进消息、太长截掉、没转出字写说明、只取要用的；真的一轮里模型收到文字）。都在假模型、假主机上。

### D-57 暂停、恢复员工，叫停组长时连带小兵 · 提议（backlog F-23 ⑪ 第三步）

背景：方案 `docs/ip/sub-agents-design.md` 3.4 节和第 5 节第 3 步，在 D-49 上加。小兵面板要能暂停、恢复某个小兵；组长喊停时麾下小兵一起停。暂停对所有员工都能用，不只是小兵。

- **新请求**（都是日常权限：只停、不多花钱，和 `stop_agent` 一样日常设备随时能用）：
  - `pause_agent { agent_id, author?, cascade? }`：把员工标成暂停。手上这一轮马上停下，停法和 D-49 的叫停一样（模型流断开、外部引擎整组终止、进行中的工具调用丢弃），但排着的不清。暂停期间来的消息留在收件箱里，不开始。`author` 和 `stop_agent` 一样，配对设备发来的换成设备名。
  - `resume_agent { agent_id, cascade? }`：去掉暂停。被暂停打断的那一轮从对话里重新做一遍（人说的话还在对话里），排着的接着做，次序不变。
  - `list_paused_agents`：暂停着的员工，按 id 排。
  - 前两个回复 `PauseState[]`（新类型 `PauseState { agent_id, paused_by? }`，`paused_by` 是谁暂停的，没暂停时不出现）：先是这位员工，`cascade` 时后面跟着麾下小兵（按 id 排）。已经暂停的再暂停不变（不换暂停人、不推事件），没暂停的恢复也不变，都不报错。员工不存在时报错。
- **`stop_agent` 加 `cascade?`**：`true` 时麾下小兵一起叫停，各自按 D-49 停下、清掉排着的。回复的 `StopOutcome` 多一项 `sub_agents?`：连带叫停了哪些小兵（手上没活的也列上，没有时不出现）；`running`、`queued` 还是组长自己的。
- **暂停停下的这一轮**：
  - 照样在 `turns` 表记一行，`ok = false`、`error = "被 <谁> 暂停"`。
  - 对话里留一句系统消息（`Notice::TurnCancelled`）：“<谁> 暂停了 <员工>，这轮先停下，恢复后接着做。”
  - 推 `turn_cancelled`，多一项 `paused: true`（叫停时不出现），`dropped` 为空。
  - 这一轮回到排队里（实时状态的 `queued`），恢复后最先做。
- **新事件 `agent_pause_changed { agent_id, paused_by? }`**：员工被暂停（`paused_by` 是谁）或恢复（不带 `paused_by`）时推，连带的小兵各推一条。只在状态真的变了时推。
- **暂停时叫停**：排着的照 D-49 清掉（包括被暂停打断的那一轮），员工还是暂停着，要人恢复。叫停和恢复几乎同时到时算叫停。
- **暂停只在内存里**（维护者定）：重启后都恢复正常，不存库，也不进 `org.console`。员工被拿掉（D-42）时暂停跟着没了。
- 不加 `ip bench`：每一轮开始前和进行中各多看一个 `watch` 通道，没有新的热路径。`ip bench agents` 照旧要过。
- 测试：运行时（假模型每片等 300 毫秒：做到一半暂停，`turn_cancelled` 带 `paused`、记一行“被 张三 暂停”、再暂停不换暂停人；暂停期间来的消息不开始、实时状态里两条都排着；恢复后两条按次序做完。暂停时叫停：排着的清掉、还暂停着，恢复后新来的照常做。连带：不带 `cascade` 只停组长；带上时组长和小兵一起暂停、恢复，叫停组长时小兵在做的那一轮停下、`sub_agents` 列出两个小兵）；`/ws`（日常设备能 `pause_agent`、`resume_agent`、`list_paused_agents`、带 `cascade` 的 `stop_agent`；暂停人记成设备名；暂停不存在的员工报错）。都在假模型、假主机上。

### D-58 附件放进员工的工作目录 · 提议（backlog F-23 ⑥ 第二步）

背景：App 桌面外壳的后端适配清单第 6 项第二步的第二件（维护者 2026-11-29 定，第一件见 D-56）。附件原来只写进给模型的消息，员工的 shell、文件工具和外部引擎（Codex 等）打不开原文件。

- **什么时候放**：有工作目录的员工（有工具箱的，外部引擎都有）每一轮开始时，把对话里最近一次摘要之后人发的附件写进工作目录。已经在了（同样大小的普通文件）就不再写，只取还没放进去的内容。没有工作目录的员工不放。
- **放在哪**：`<工作目录>/attachments/<附件 id>/<文件名>`。每个附件一个目录，同名文件不会互相覆盖；文件名再清理一遍，只留一层，去掉路径分隔符和控制字符。
- **不越出工作目录**：工作目录员工自己能改，他可以把 `attachments` 换成指到别处的符号链接。所以写之前核对：
  - 从工作目录往下的每一层目录都不能是符号链接，路上有同名的文件也不写；
  - 目标目录解析后还在工作目录里；
  - 先写临时文件再改名，目标处原来是符号链接时换掉链接本身，不改它指着的文件。
  - 放不进去的只记日志，这一轮照常。
- **告诉员工**：
  - 内置循环：附件说明后面加一句“[附件「季报.pdf」的原文件在你的工作目录：attachments/<id>/季报.pdf]”。文字附件、PDF 转出来的文字（D-56）照旧写进消息。
  - 外部引擎：交给它的输入后面列出“[人发的附件已经放进你的工作目录：季报.pdf：attachments/<id>/季报.pdf、…]”。
- **要注意**：员工的工作目录如果配成了一个项目目录（比如运维岗位指向要维护的仓库），附件也会放进那个目录的 `attachments/` 下，成为没被 git 跟踪的文件。放进去的文件不自动删。
- 不加 `ip bench`：一轮开始时每个附件查一次文件在不在，只有没放进去的才读库、写文件。
- 测试：放文件（路径清理；只写一次、只取没放的；取不到的不在结果里；`attachments` 是指到外面的符号链接时不写、外面什么都没多；目标文件是符号链接时换掉链接、外面的文件不变）；运行时（有工作目录的员工文件真的写进去、模型看到路径、转出来的文字照样给；没有工作目录的不写、不提路径；外部引擎的工作目录里有文件、输入里列出路径）。都在假模型、假引擎上。

### D-59 组长自己派临时小兵 · 提议（backlog F-23 ⑪ 第四步）

背景：方案 `docs/ip/sub-agents-design.md` 3.3 节和第 5 节第 4 步。组长拆活时，能独立做的子任务交给临时小兵，做完自动收起。维护者 2026-11-28 定了：默认关、每位组长同时最多 3 个、只有两层、做完删掉。D-58 和 v0.45 留给开着的 #102。

- **岗位开关**：`Role` 加两项，都可以不写，不写时协议里不出现：
  - `spawn_sub_agents?: true`：这个岗位的组长有 `spawn_sub_agent` 工具。每个小兵是一位新员工、从零读任务说明，会多花钱，所以按岗位开，默认关。
  - `max_sub_agents?`：每位组长同时最多几个临时小兵，省略时 3（`DEFAULT_MAX_SUB_AGENTS`）。
  - 校验（ip.yaml 和在线改岗位 D-44 一样）：协调岗位不能开 `spawn_sub_agents`（协调员不带小兵，D-50）；`max_sub_agents` 要在 1 到 10 之间。
- **工具 `spawn_sub_agent { name, specialty, task_title, task_description? }`**：只给开了开关的岗位里不是小兵的员工，外部引擎经 `/mcp` 也拿得到（D-19）。
  1. 主机照 D-42 的 `create_agent` 在线建一个小兵，存进 `org.console`，整份校验，推 `org_changed`。小兵的字段：
     - id 是 `<组长 id>-tmp-<6 位十六进制>`，撞上已有的员工时换一个重试。
     - `lead` 是组长，岗位和组长一样，`lifecycle: ephemeral`，`specialty` 是给的那句。
     - 工具开关跟组长，石雕形态按 id 挑，模型用岗位的。
     - 工作目录和组长用同一个（组长在 ip.yaml 里写了 `workspace` 就用那个，否则 `<data_dir>/workspaces/<组长 id>`），组长直接读得到他交回的报告；主机重启后还在的临时小兵也一样。几个小兵写不同的文件名，靠任务说明，不加锁。真模型评测发现原来各用各的目录时组长读不到报告、又自己重写一遍（v0.48）。
  2. 照 `create_task` 建一个任务派给他：派活人是组长，派活的对话是组长这一轮的对话，结果写回这里。和组长自己用 `create_task` 派给小兵完全一样（委派层数、验收照旧）。任务没建成时把刚建的小兵删掉。
  3. 回复小兵的名字、id 和任务 id，并说不用查进度、不用等：还要派的接着派，派完手上没有别的事就结束这一轮，交回时会被叫回来。工具说明里也这样写，并点名不要用 `list_tasks`、`list_dir`、`read_file`、`shell` 查进度或等着。真模型评测发现组长派完会查进度、`sleep` 等着（v0.51）。
  - 报错（工具结果 `ok: false`，这一轮接着走）：
    - 已经有 `max_sub_agents` 个临时小兵，报错里列出他们。
    - 调用的人自己是小兵：只有两层，不能再派。
    - 主机不是按 ip.yaml 启动的：不能在线改组织（`App::new` 起的测试主机就是这样）。
    - 参数为空。
- **收起**：任务变成 done 或 cancelled 时，负责人是临时小兵、手上也没有别的没结项的任务，就在后台等他这一轮做完（收件箱空了），照 D-42 的 `delete_agent` 删掉，推 `org_changed`。
  - 他的对话、任务、轮次记录照旧留着。
  - 受阻和等验收的不算结项，小兵留着等人看。
  - 删的时候他又忙了，就过 5 秒再试，最多等 30 分钟，之后留给人在 App 里删。
  - 只自动收临时的：常驻小兵和 App 里建的普通员工都不动。人在 App 里建的临时小兵（D-50 的 `lifecycle: ephemeral`）任务结项后也会被收起。
  - 没做：任务改派给别人时，原来的临时小兵不收起（手上没任务了也留着），等人删。
- **运行时和主机的分工**：运行时管工具、上限和什么时候收起，建、删员工经新接口 `ip_runtime::sub_agents::SubAgentHost` 交给 ip-server（`org_admin::SubAgentHost`，和 App 的在线改组织走同一条路）。`App::from_config` 装上它，`Runtime::shutdown` 时放掉。
- **App**：岗位编辑里多一个“组长能自己派临时小兵”的勾选（选了协调岗位时不能勾），`max_sub_agents` 原样带回。临时小兵随 `org_changed` 出现在组长麾下（D-50 的 `HostSubAgentSyncPort`），收起时消失，不用另接。
- 不加 `ip bench`：只在组长调这个工具和任务结项时多一步，不在每一轮的热路径上；收起时的等待在后台。
- 测试：运行时（假模型和假的建小兵的一方：岗位没开时没有这个工具；开了时组长调一次就建一个同岗位、临时、归他管的小兵，任务派给小兵、派活人是组长、结果写回组长的对话；受阻不收起；人设 done 后等小兵闲下来收起，任务留着；上限 1 时第二次报错；没装建小兵的一方时报错）；服务端（校验：协调岗位不能开、上限 0 和 11 报错；在线改组织：建在组长麾下、存进数据库、推 `org_changed`，常驻的不收，收起后数据库里也没了）；App（岗位编辑的勾选、上限原样带回、勾协调岗位时关掉）。都在假模型、假主机上。
- 真模型评测（2026-11-29，`gpt-6-luna`，记录见 `docs/ip/evals/2026-11-29-sub-agent-split/`）：没明说时三份小短评组长都自己写、小事不乱派；人明说要分头做时整条链路走通（派 3 个、交回、收起、组长读报告汇总），花费约 6 倍、用时约 2–3 倍。组长派完会查进度、不马上结束这一轮；工具说明和结果改成派完就结束这一轮以后（v0.51，记录见 `docs/ip/evals/2026-11-30-sub-agent-turn-end/`），6 遍都派完就结束（改之前 3 遍里 2 遍查了进度），整套 4 题 3 遍都过。`ip eval` 为此加了 `first_turn_no_tools`：人发问题引起的那一轮里不该成功调用的工具。

### D-60 小组名和小兵进度 · 提议（backlog F-23 ⑫ 第 4 条）

背景：App 桌面外壳的后端适配清单第 12 项第 4 条，D-48 留下的那部分。顶部的小组卷帘按“组长 + 麾下小兵”分组，组名原来由 App 用岗位名加“组”拼出来；小兵的进度 App 自己编（按本机记的步骤数算）。

- **`Role.squad_name`**（可以不带）：小组的正式名称，如“宏观研究组”。只给人看，不进提示词。
  - ip.yaml 的岗位、`create_role`、`update_role`（D-42、D-44）都能写，和岗位一起整份校验：不能是空的、前后不能有空白、最多 24 个字（`MAX_SQUAD_NAME_CHARS`）、不能有换行等控制字符。
  - 没写时不出现在协议里，旧客户端看到的和原来一样。
- **小兵进度不加新接口**：方案（`sub-agents-design.md` 第 2 节）已经定了小兵就是带 `lead` 的员工，`list_progress` 里每位员工一行，小兵也在里面。主机这边不用改。
- **App**：
  - 卷帘的组名：岗位写了 `squad_name` 就用它，没写照旧用岗位名加“组”。岗位编辑框加“小组名（可选）”，去掉首尾空白，清空就不带这一项。
  - 小兵的任务和正在做的一轮，挂到组长名下（组长行下面一行小兵），进度、步数、预计剩余时间用主机进度表里小兵那一行的估算。
  - 主机进度表里有这位小兵、但他没在做事时，不再按本机的状态编一条进度；旧主机（没有进度表）照旧。
- 不加 `ip bench`：岗位多一个可选字段，校验只在改组织时做。
- 测试：组织校验（能写、空的、前后空白、控制字符、太长都拒、24 个字正好能写、没写时 JSON 里没有）；`/ws`（`update_role` 带上小组名存下、下发，空的拒）；App（小组名用在卷帘上、没写时用岗位名加“组”；小兵的任务和这一轮挂在组长名下、进度用主机的、主机说闲着的不编；编辑框发出去时去掉空白、清空不带、太长不发）。都在假模型、假主机上。

### D-61 删除附件 · 提议（backlog F-23 ⑥ 第二步）

背景：App 桌面外壳的后端适配清单第 6 项第二步剩下的一件。维护者 2026-11-29 定：只有管理设备能删，连员工工作目录里放进去的副本一起删，消息里留“附件已删除”。

- **新请求 `delete_attachment { attachment_id }`**（管理权限，日常设备报“做不了”）：回复 `DeletedAttachment { attachment, workspace_copies }`。删过的再删照样成功；没有这个附件报“找不到附件”。设备连上时删除人换成设备名，和别的请求一样。
- **存储**（迁移 0008）：`attachments` 加 `deleted_ms`、`deleted_by`。删除时不删这一行（消息里还引用着它）：内容清空、转出来的文字清掉，记下谁、什么时候删的，再删不改。存储的事件表记一条 `attachment.delete`。删掉的附件：
  - `read_attachment` 报“附件 <id> 已删除”；
  - `send` 带上它报“附件 <id> 已删除，不能再发”；
  - 存储的 `attachment`、`attachment_data` 不再给它，`attachment_texts` 本来就没有了（文字清掉了）。
- **员工工作目录里的副本**（D-58）：删掉每位有工作目录的员工的 `attachments/<附件 id>/`。和放的时候一样不跟着符号链接走：`attachments` 是符号链接时不碰；`<附件 id>` 是符号链接时只删链接本身。删不掉的只记日志。
- **给模型的消息**：员工的每一轮开始时查一次对话里的附件哪些删了；删了的不再放进工作目录，消息里写“附件「季报.pdf」（2 KB）已经被管理员删除，内容看不到了”，不给内容、不给转出来的文字、不写路径。
- **新事件 `attachment_deleted { attachment_id }`**：删掉后推，各端把引用它的消息里的附件换成“附件已删除”，丢掉取过的内容。
- **App**：管理设备上长按（桌面上右键）消息里的附件，确认后删；删掉的（自己删的、收到事件的、读的时候主机说删了的）显示“附件已删除”。日常设备长按没有反应。
- **控制台**：管理权限下附件旁边多一个“删除”按钮（先确认）；收到事件、读的时候主机说删了，都换成“附件已删除”。
- **要注意**：外部引擎（Codex 等）如果已经读过或复制过文件，删不到它那里；已经删掉的员工的工作目录不管；一位员工这一轮刚取到内容、还没写进工作目录时正好删了，那一份可能留下（下一轮不会再放）。
- 不加 `ip bench`：删除是人偶尔做的事；员工每一轮开始时多一次按 id 查表，只在对话里有附件时查。
- 测试：存储（只留说明、内容和文字清空、读不到、再删不改删除人、没有的回空）；放文件（删掉目录、别的附件不动、没有的不算、清理过的 id 删不到外面、`<附件 id>` 是符号链接只删链接、`attachments` 是符号链接不碰）；运行时（工作目录里的副本删掉、下一轮不放回去、模型看到“已经被管理员删除”、不给转出来的文字）；`/ws`（日常设备删不了；管理设备删了推事件、读不到、不能再发、历史里说明还在、再删成功、没有的报找不到）；App（长按确认删除、取消不发、收到事件显示已删除、日常设备不弹、主机说删了的图显示已删除）。都在假模型、假主机上。控制台在本机起的主机（假模型端点）上用无头 Chromium 点过删除。

### D-62 限流和退回默认模型的反馈 · 提议（backlog F-23 ④ 第三步）

背景：App 桌面外壳的后端适配清单第 4 项，D-55 留下的反馈。维护者 2026-11-29 定：这次只做模型限流（429）和预算紧张退回默认模型两种；全队共享预算不加（D-55），共享工具争用不做。只加提示，不改花费和质量。

- **模型限流**（`kind: rate_limited`，`endpoint` 是端点名，`capacity` 是端点的并发上限）：
  - 模型客户端（`ip-models`）遇到 429、退避重试前，往输出里先发一条新的流事件 `RateLimited { wait_ms, attempt }`；5xx、连不上的重试不发。原来的重试次数、退避时间不变。
  - 员工这次调用收到它，就列进这个端点的提示（`disposition: retrying`），原因写“端点限流了，4 秒后第 2 次重试”，再来就换一句；这次调用结束（拿到回复、出错、被叫停都算）就拿掉。
  - `summary` 写“模型端点「deepseek」限流了（返回 429），N 位员工等一会儿自动重试”。
  - 压缩上下文的那次调用也算；岗位记忆提炼、语义分派不推（后台的事，等着就是）。
- **预算紧张退回默认模型**（`kind: budget_downgrade`，`endpoint` 是岗位 id，`capacity` 是 0）：
  - 这一轮要升级、岗位今天的预算到了紧张线、员工又保不住升级模型时（D-55 的判断不变），整轮列进这个岗位的提示（`disposition: downgraded`），原因写“这一轮要升级，但岗位预算紧张、重要度 50% 不到 70%，用默认模型”；这一轮结束就拿掉。
  - 带 `budget`（岗位、已用、上限），`summary` 写用到了百分之几、几位员工这一轮用默认模型。
- 都走现有的 `resource_contention`：列表变了推一次，空了推一次空的 `queue` 清掉；`list_resource_contention` 也带上现在的。`ResourceContention` 的 `kind` 多 `rate_limited`、`budget_downgrade`，`QueueDisposition` 多 `retrying`、`downgraded`。
- **App**：认这两种和两个新处境。天穹右上角的提示条写主机那句话和“等着重试：<员工>”或“用默认模型：<员工>”，员工三栏窗口的重要度卡片写原因；清掉就收起。
- 不加 `ip bench`：限流时才多推一次；退回默认模型的判断本来就有，只多推一次。员工每一步多看一种流事件。
- 测试：模型客户端（429 时先发 `RateLimited`，带等多久和第几次；503 重试不发）；运行时（假模型先报两次限流：列上、换原因、`list_resource_contention` 拉得到、拿到回复后清掉；预算紧张时 lo 被列上、这一轮结束清掉，hi 保住升级模型不推）；App（提示条和卡片显示、清掉收起）。都在假模型、假主机上。

### D-63 定时任务失败重试，还失败才通知 · 提议（backlog D-7）

背景：运维岗位在生产上跑了一周，模型端点过载（overloaded）时定时任务那一轮直接失败，不重试也没人知道（[验收记录](acceptance-2026-12-01-ops.md)）。维护者 2026-12-02 定：失败时重试三次，还失败就通知。

- `ScheduleSpec` 加 `retries`（整数，默认 3，0 是不重试，最多 10）。等于默认值时协议里不带，旧 App 照样能解析；App 编辑定时任务时不改它、原样带回。
- 只对写了 `to` 的定时任务生效：按路由分派的事先不知道交给谁，照旧。
- 定时任务开的对话的第一轮失败（`turn_failed`）时，等 1 分钟再叫这位员工接着这段对话做（`dispatch`，`escalate` 照定时任务写的），再失败等 2 分钟、4 分钟……最多 `retries` 次。第一轮做完或被人叫停就不管了；员工后来又被叫回这段对话（卡片答复、任务回报）失败的不算。
- 重试期间这段对话的失败不发通知（D-32 的“一轮失败”）。重试用完还失败：这次运行的记录改成 `ok: false`，`detail` 写“重试 N 次仍失败：<原因第一行>”，推 `schedules_changed`；发一条 `failed`、要人处理的通知，标题“定时任务·<id> 重试 N 次仍失败”，点开去这段对话。通知照各设备的设置走 `/ws` 和推送。
- 服务停机时不再等，重启后不接着重试（和错过的时刻不补跑一样）。
- 不加 `ip bench`：通知规则只在 `turn_failed` 上多查一次集合，集合平时是空的。
- 测试：假模型先报两次 529、第三次回复，`retries: 2` 救回来，不发失败通知；一直 529 时重试 2 次后只通知一次、运行记录改成失败、对话里三条失败提示；`retries` 默认 3、协议里不带，超过 10 拒绝。都在假模型、假主机上。

### D-68 多节点：总控和节点 · 提议（backlog D-18，[#216](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/216)）

背景：维护者 2026-12-10 要多台云 Linux 主机各跑一套内核，接到同一个控制台上。规格、架构比较、部署和分步见 [multi-node.md](multi-node.md)，这里只记接口。

- **总控和节点**：`ip.yaml` 写了 `hub:`（`enabled` 省略算打开）的主机是总控，自己也是一个节点，id 是 `local`。写了 `node:` 的主机是节点，主动连总控的 `/node`，不开入站端口。两段不能同时写（不做级联），启动时检查。控制台和 App 只连总控。
- **加入**：加入码 `ipj_` 加 uuid v4，只能用一次，10 分钟内有效，一个有效期内猜错 10 次作废所有待用的。`POST /node/join {code, hostname}` 回 `{node_id, token, name, hub_name}`。节点令牌 `ipn_` 开头，总控只存 SHA-256，节点放在密钥文件里，`ip.yaml` 只写环境变量名（`node.token_env`）。`GET /node/check`（带节点令牌）回 `{node_id, name, hub_name, protocol}`，给 `ip check` 用。这三个地址带 `Origin` 的请求一律拒绝。
- **吊销**：删记录，正连着的连接用关闭码 4401 关掉；节点之后每 10 分钟才试一次，日志写明被吊销。这一版不做换令牌。
- **`/node` 协议**（JSON，`NODE_PROTOCOL = 1`）：节点先发 `node_hello {protocol, version, epoch, latest_seq, hostname, agents}`，总控回 `welcome {node_id, name, hub_name, resume_from}`；总控发 `call {call_id, caller: {name, scope}, request}`，节点回 `result {call_id, ok, data|error}`；节点把自己 `/ws` 的事件帧原样发上来，总控换成自己的序号、加上 `node`，写进自己的事件日志（D-29）；节点从 `resume_from` 补不上时发 `lagged`，总控给控制台发 `node_resync`。节点在 `welcome` 后马上、之后每 15 秒发 `status {status: HostStatus}`（第 2 步），比 1 秒还密的总控丢掉。第 3 步起节点把自己的通知发成 `alert {alert}`、`dismiss {tag}`，自己不再发 Web Push；总控限速（平均每秒 1 条、一下子 30 条，多的丢掉），标签改成 `node:<节点 id>:<原标签>`，标题前加 `【节点名】`，打上 `node`，交给自己的通知（D-32）照常推。节点断开 60 秒没回来，总控发“需要我”级别的 `node_offline` 通知（标签 `node:<节点 id>:offline`），回来时撤掉。总控每 15 秒 ping，45 秒没动静算离线；节点重连从 1 秒加倍到 30 秒；协议版本不同时节点显示 `incompatible`、不转发。每个节点有单帧大小和事件速率上限。
- **转发**：30 秒没回报错（`hub.call_timeout_secs`，1 到 600），上传附件 120 秒；节点离线马上报错，不排队。
- **权限**：总控先按设备的权限检查（`daily_allows`），再带上设备名和权限转发；节点按设备权限和 `node.max_scope`（默认 `admin`，可设 `daily`）里低的那个再查一次。节点冒充不了别的节点（总控按连接打 `node`），也不能往总控发请求，只能回发给它的 `call_id`。
- **`/ws` 新增**（向后兼容，协议版本还是 1）：
  - 请求外层加可选的 `node`：省略或 `local` 是总控自己。设备、通知、推送、节点管理的请求总在总控上处理，带了也忽略（`node_wire::hub_local`）。
  - 第 3 步：只读的列表请求（`list_agents`、`list_roles`、`list_threads`、`list_tasks`、`list_approvals`、`list_reports`、`spend_today`，`node_wire::fanout_allowed`）可以带 `node: "*"`，总控并发问自己和所有节点，回 `NodeReply[] {node, ok, data?, error?}`，总控排第一；没回成功的那份 `ok: false`。别的请求、不是总控的主机收到 `*` 报错。
  - 第 3 步：`Alert` 加可选的 `node`（总控转来的节点通知才有），`AlertKind` 加 `node_offline`。
  - 新请求：`list_nodes`（日常权限能用，回 `NodeInfo[]`，总控排第一；没打开总控时回空列表）；`create_node_invite {name, labels?}`（回 `NodeInvite`）、`rename_node {node_id, name}`、`set_node_labels {node_id, labels}`、`revoke_node {node_id}`（管理权限）。
  - 事件帧加可选的 `node`，只有总控转来的节点事件才有。新帧 `node_changed {node: NodeInfo, removed}`、`node_resync {node}`，第 2 步加 `node_status {node, status: HostStatus}`（在线节点和总控自己，约 15 秒一次，不编号、不补发）。
  - 新类型 `NodeInfo {id, name, labels, state, is_hub, joined_at_ms, last_seen_ms, version?, hostname?, agents?, status?}`（`state`：`online`、`offline`、`incompatible`；`status` 第 2 步加，只有在线的节点和总控自己有）、`HostStatus {at_ms, cpu_percent?, cpus?, mem_used_bytes?, mem_total_bytes?, disk_used_bytes?, disk_total_bytes?}`（CPU 是两次取样之间忙的比例，内存是 `MemTotal` 减 `MemAvailable`，磁盘是数据目录所在的文件系统；读不到的项没有）、`NodeInvite {code, name, labels, expires_ms, command?}`。
- **路由**：人选节点，不自动分配。在节点上建员工、岗位就是带 `node` 发 `create_agent`、`create_role`；`send` 不带 `agent_id` 时交给那个节点自己的路由；定时任务在建它的节点上跑。不同节点的 id 可能重复，客户端一律按“节点 + id”区分。
- **配置和命令**：`hub: {enabled, name, public_url, call_timeout_secs}`；`node: {hub_url, token_env, max_scope}`，`hub_url` 只接受 https（本机和 `*.ts.net` 可用 http）。`ip node invite`、`ip node list`（总控）；`ip node join`、`ip node leave`（节点）；`ip check` 多一项。
- **基准**：`ip bench hub`，经总控转发比直连多出的时间，目标每个请求不到 5 ms。
- **定下的**（维护者说“按 plan 执行”，照 Claude 的建议，可以改）：总控是 `ip serve` 里的开关，不单独一个进程；`node.max_scope` 默认 `admin`；团队上下文这一版各节点一份；节点留着自己的控制台，只监听 `127.0.0.1`；不自动挑节点。
- **分步**：1 注册和转发；2 节点状态（CPU、内存、磁盘，`node_status`）和控制台界面；3 汇总（`node: "*"`）和通知；4 部署文档和 App；5 在至少两台云 Linux 主机上用真实模型验收。
- **不做**：跨节点自动分配、跨节点派活、搬员工、共用团队上下文、指标历史、总控高可用和级联、远程安装升级、从总控进节点终端或看日志、换令牌。
- 第 5 步已于 2026-12-30 通过[双云复验](multi-node.md#133-双云复验)，覆盖经代理的 WSS 自动重连、任务恢复、跨机真实模型对话和数据隔离。

---

## 10. 浏览器

### D-39 浏览器走 Playwright MCP，`mcp_servers` 加 `tools` 白名单 · 提议（backlog E-5）

- 不自研浏览器自动化，删掉一直是空壳的 `ip-browser` crate。需要浏览器的岗位在 `mcp_servers` 里配一项 Playwright MCP（stdio，`npx -y @playwright/mcp@<写死的版本>`），推荐参数和配法见 [browser.md](browser.md)：`--headless --isolated --no-webmcp --image-responses omit`，`--blocked-origins` 写上云主机元数据地址，`cwd` 指向单独建好的目录，一个岗位一项。
- `mcp_servers` 的每一项加可选字段 `tools`：服务器上工具的原名列表。写了的，只把单子里的工具交给员工（`specs_for` 里只有它们，`call` 调别的回“没有工具”）；省略表示服务器列出的全部，和原来一样。单子里写了、服务器上没有的名字，连上时记一条警告，不报错。名字为空或重复是配置错误。harness 自己按服务器调的 `call_json`（团队上下文取包）不受白名单影响。
- 原因：Playwright MCP 没有关掉某个工具的开关，它的 `browser_run_code_unsafe` 在它自己的 Node 进程里执行任意代码，而 stdio 子进程不在沙箱里，只能在 I.P. 这一侧挡住。白名单而不是黑名单，是为了服务器以后新加的工具不会自动交给员工。
- 推荐白名单 14 个工具（`browser_navigate`、`browser_navigate_back`、`browser_snapshot`、`browser_find`、`browser_click`、`browser_type`、`browser_fill_form`、`browser_select_option`、`browser_press_key`、`browser_hover`、`browser_wait_for`、`browser_tabs`、`browser_handle_dialog`、`browser_close`），不给执行代码、传本机文件、截图和看网络请求的工具，理由见 browser.md 第 3 节。
- [Docker 部署](deploy-docker.md)通过独立的 Playwright MCP 容器接入（E-16），每个 HTTP 会话有独立的浏览器上下文。暂不支持保留登录状态或给同一配置下的员工逐人分配上下文。
- 测试：`ip-mcp` 单元测试用假服务器测白名单（只交出单子里的、调别的被拒、写错的名字只警告、`call_json` 不受影响）和配置检查；`crates/ip-mcp/tests/playwright.rs` 用真的 Playwright MCP 跑推荐配置，设好 `IP_TEST_PLAYWRIGHT_MCP` 并传 `--ignored` 才跑，CI 不跑。2026-11-24 在 macOS 上用 Google Chrome 和 0.0.86 跑通过；Docker 的 HTTP 测试见 E-16，未让模型操作网页。

---

## 修订记录

| 日期 | 版本 | 改动 |
| --- | --- | --- |
| 2026-11-10 | v0.1 | 初稿。范围：Slack（Socket Mode）、假渠道先行、MCP 服务端、Codex 引擎只给运维测试岗位 |
| 2026-11-10 | v0.2 | Q-02、Q-03 选定方案 C，关闭；新增 D-26（系统消息类型）、D-27（渠道用户来源），已定；新增 M2-0、测试 T11；D-03、D-04、D-07 随之更新 |
| 2026-11-10 | v0.3 | D-26、D-27 已实现（#20），M2-0 完成 |
| 2026-11-10 | v0.4 | D-17 到 D-19 已实现（#21），M2-3 完成。D-18 补充：签发令牌时必须给最长期限 `ttl` |
| 2026-11-10 | v0.5 | D-20 到 D-25 已实现（#22），M2-4 完成（用假 codex 验证）。Q-04、Q-05 关闭。和提议的不同：引擎配置放在顶层 `engines` 下（D-21）；`CODEX_HOME` 移到 `data_dir/engines/<员工 id>`，不在工作目录里（D-22）；内置循环不包装成 `BuiltinEngine`（D-20） |
| 2026-11-10 | v0.6 | D-02 接口类型、D-09 假渠道已实现（#23）；D-10 的 13 个测试已写好，标了 `#[ignore]`，接入点是 `channel_tests.rs` 的 `attach`。D-07 补充：不符合 `approvers` 的点击用 `HubError::Rejected` 返回，由渠道只给点击的人看 |
| 2026-11-10 | v0.7 | M2-1 改由 Claude 完成：D-01、D-03 到 D-08 已实现（#24），D-10 的 13 个测试全部通过。补充：接入用 `channels::start`；同一会话的并发首条消息用 `claim_binding` 处理；第一次接入的渠道不补发历史；D-05 做在 `resolve_approval` 里，控制台选定也会补上员工；D-06 最多找 8 层；假渠道的去重 key 改为进程内全局递增 |
| 2026-11-10 | v0.8 | M2-2 改由 Claude 完成：D-11 到 D-16 已实现（#25），用假 Slack 服务器验证。Q-01 按建议关闭。D-14 的 :eyes: 表情作废，D-15 不再需要 `reactions:write`。补充：含 `<@机器人>` 的 `message` 事件也能开启会话；线程里 @机器人 也能开启会话；`markdown` 块被拒时退回纯文字；`ip.yaml` 增加 `api_url` |
| 2026-11-10 | v0.9 | 分工改为：Claude 写代码、改规格、推 PR，维护者审查、合并并拍板待定问题。所有负责人都改为 Claude；M2-5、M2-6 的依赖写明需要维护者提供的账号和 key |
| 2026-11-10 | v0.10 | 为真实验收做准备（#26）：新增 `ip check` 自检命令和验收手册 `docs/ip/m2-acceptance.md`，M2-5、M2-6 按手册做 |
| 2026-11-15 | v0.11 | 新增 D-28（提议，#69）：确认前先存下信封，暂时失败重试，重启接着处理；去重改到处理成功之后，同一渠道串行处理。D-02 的 `Hub` 加 `stash`、`stashed`、`settle`；D-03 原来“去重在处理之前写入”的说明作废；D-08 加 `channel_envelopes` 表；D-10 加 T12–T14 |
| 2026-11-16 | v0.12 | 只改状态，接口没变：M2-6 完成（真实 Codex 2026-11-14 跑通 `examples/ops-demo`），M2-4 和 D-22 里“没有在真实的 Codex 上跑过”的说法按验收记录改了。PR 编号指私有开发仓库里的 PR |
| 2026-11-16 | v0.13 | 新增第 9 节和 D-29（提议，backlog F-6）：`/ws` 的协议版本号、事件序号和重连补发 |
| 2026-11-16 | v0.14 | 新增 D-30（提议，backlog F-7）：设备配对、设备令牌、设备署名和吊销 |
| 2026-11-16 | v0.15 | 新增 D-31（提议，backlog F-8）：设备权限“日常”“管理”，按请求类型放行、默认拒绝；`who_am_i` 的 `can_manage_devices` 换成 `scope` |
| 2026-11-16 | v0.16 | 新增 D-32（提议，backlog F-9）：通知规则、每台设备的通知设置、`alert` 和 `dismiss` 两种服务端帧 |
| 2026-11-16 | v0.17 | 新增 D-33（提议，backlog F-10）：Web Push、`push_key`、`subscribe_push`、`unsubscribe_push`、`presence` 四个请求，`ip.yaml` 的 `push.contact` |
| 2026-11-16 | v0.18 | 新增 D-34（提议，backlog F-11）：配了令牌时 `/ws` 和 `/pair` 接受桌面 App 的来源 |
| 2026-11-21 | v0.19 | 新增 D-35（提议，backlog F-21）：手机 App 的锁屏推送照 Web Push 发给项目运营的中转 `ip-relay`，中转转给 APNs、FCM；`ip.yaml` 加 `push.hosts`，推送负载上限降到 2800 字节。`/ws` 协议不变 |
| 2026-11-21 | v0.20 | 修 Codex 续接会话时用量重复记账（backlog E-10，提议，等工程师审查）：D-23 的引擎会话表加四列累计用量，D-20 的 `TurnContext` 加 `session_usage`、`TurnReport` 加 `session_usage`；每轮只记和上一轮累计值的差。只用假 codex 测过，累计值的数字取自 2026-11-14 真实 Codex 的核对 |
| 2026-11-21 | v0.21 | 新增 D-36（已实现，backlog E-6）：Claude Code 引擎（`kind: claude_code`），和 Codex 共用进程管理；第 6 节改名为“外部引擎” |
| 2026-11-21 | v0.22 | 新增 D-37（提议，backlog E-12）：Socket Mode 的 WebSocket 按 `HTTPS_PROXY`/`NO_PROXY` 等环境变量经 HTTP 代理的 CONNECT 隧道连接，规则和 Web API 一致；支持代理 Basic 认证；D-11 加一句指向 D-37。只用本地假代理和假 Slack 测过 |
| 2026-11-22 | v0.23 | D-35 加 iPhone 的实现（F-21 之五，提议，等工程师审查）：通知扩展解密、改写 APNs 送来的通知，“已在别处处理”撤掉旧的、换成不响铃不亮屏的；私钥放 App 和扩展共用的钥匙串分组。`/ws` 协议和中转都不变。没在真 iPhone、真 APNs 上收过 |
| 2026-11-24 | v0.24 | 新增 D-38（提议，backlog E-13）：员工回复里提到的 `reports/<文件名>.md` 由投递器读出、作为 `Outbound::Report` 发进同一会话，Slack 用三步上传发成文件，没有 `files:write` 时把正文贴成文字；链接改写成“附件 x.md”；同一会话同一版本 7 天内只发一次；D-15 加 `files:write`，`ip check` 提醒缺这项权限。现有清理仅涉及入站记录，此次补清理过期报告条目，保留其他投递记录 |
| 2026-11-24 | v0.25 | 新增第 10 节和 D-39（提议，backlog E-5）：浏览器走 Playwright MCP，删掉空壳 `ip-browser`；`mcp_servers` 每项加可选的 `tools` 白名单，只把单子里的工具交给员工。第 1 节“本阶段不做”里那一条指向 D-39。只用真的 Playwright MCP 在 macOS 上跑过集成测试，没让模型用过 |
| 2026-11-27 | v0.26 | 新增 D-40（提议，backlog F-23）：App 桌面外壳的第一批协议补充：`ThreadSummary.last_agent_id`（`threads` 表加列，迁移 0002）、`Role.coordinator`（最多一个）、星图轨道表 `list_orbit_pins`、`set_orbit_pins` 和事件 `orbit_pins_changed`；D-31 的日常权限加这两个请求。只在假模型、假主机上测过 |
| 2026-11-27 | v0.27 | 新增 D-41（提议，backlog F-23 ②）：任务完成待验收。`TaskStatus` 加 `pending_approval`，`Task` 加 `needs_approval`，`Role` 加 `approve_completion`，`ApprovalSubject` 加 `task_completion`；`create_task` 加 `needs_approval`，`resolve_approval` 加 `note`。只在假模型、假主机上测过 |
| 2026-11-27 | v0.28 | 新增 D-42（提议，backlog F-23 ③）：在线改组织。`create_role`、`create_agent`、`update_agent`、`delete_agent`（管理权限），事件 `org_changed`；改动存设置表 `org.console`，合并到 ip.yaml 后整份校验；`Agent` 和 ip.yaml 的员工加 `celestial_style`。只在假模型、假主机上测过 |
| 2026-11-28 | v0.29 | 新增 D-43（提议，backlog F-24）：员工的任务进度和“要人看”的时间点，第一步主机按历史推算：`turns` 表（迁移 0003）、内存里的实时状态、`list_progress`（日常权限）和 `ProgressBoard` 等类型、`ip bench progress`。D-31 的日常权限加 `list_progress`。只在假模型、假主机上测过 |
| 2026-11-28 | v0.30 | 新增 D-44（提议，backlog F-23 ⑦）：`update_role`（整个替换，岗位的员工重启）、`delete_role`（还有员工时拒绝）；`org.console` 加 `removed_roles`。只在假模型、假主机上测过 |
| 2026-11-28 | v0.31 | D-43 加 App 怎么用进度表（F-24 ②）：什么时候重拉、旧主机不再拉、时间轴不列哪些。协议没改。只在假主机上、和本机真的 `ip serve`（模型是假的）的桌面宽度下核对过 |
| 2026-11-28 | v0.32 | 新增 D-45（提议，backlog F-24 ④）：员工自报计划。`Role.report_plan`、工具 `update_plan`、`plans` 表（迁移 0004）、`PlanStep` 类型；`Estimate.plan`、`AttentionKind.planned_question`，有计划的任务按计划估进度和时间。只在假模型、假主机上测过 |
| 2026-11-28 | v0.33 | 新增 D-46（提议，backlog F-23 ⑧）：`save_schedule`、`set_schedule_enabled`、`delete_schedule`（管理权限，回复整张表）；`org.console` 加 `schedules`、`removed_schedules`；定时任务表运行中可替换、调度循环换表时重算、总是启动；D-31 的管理权限清单跟着写上。只在假模型、假主机上测过 |
| 2026-11-28 | v0.34 | 新增 D-47（提议，backlog F-23 ④ 第一步）：重要度表 `list_agent_importance`、`set_agent_importance`、`clear_agent_importance` 和事件 `agent_importance_changed`；模型端点满了时按协调员、等太久、重要度、先来后到排队，事件 `resource_contention`、`list_resource_contention`；`ModelClient::max_concurrency`；协调员名单写上重要度；`ip bench gate`。D-31 的日常权限加这四个请求。只在假模型、假主机上测过 |
| 2026-11-28 | v0.35 | 新增 D-48（提议，backlog F-23 ⑫⑯）：日常权限能 `list_schedules`；定时任务存最近 20 次运行，`LastRun` 加 `duration_ms`、`running`，`ScheduleView` 加 `avg_duration_ms`、`today_runs`；`Estimate` 加 `schedule_id`；`Task` 加 `blocked_since_ms`；`update_task` 加 `title`、`due_ms`、`clear_due`。只在假模型、假主机上测过 |
| 2026-11-28 | v0.36 | 新增 D-49（提议，backlog F-23 ⑬）：`stop_agent`（日常权限）叫停员工正在做的一轮、外部引擎整组进程终止、清掉排队的；`Notice::TurnCancelled`、事件 `turn_cancelled`、类型 `StopOutcome`。只在假模型、假引擎上测过 |
| 2026-11-28 | v0.37 | 新增 D-50（提议，backlog F-23 ⑪ 第一步）：`Agent` 加 `lead`、`lifecycle`、`specialty`、`charm_style`、`charm_tone`、`model`，新类型 `Lifecycle`；`create_agent`、`update_agent` 能写；小兵不进路由、最空闲的员工和别人的同事名单，只有组长和人能给小兵派活，小兵不能派活给员工；小兵能换默认模型。只在假模型、假主机上测过 |
| 2026-11-28 | v0.38 | 新增 D-51（提议，backlog F-23 ⑥ 第一步）：聊天附件。`upload_attachment`、`read_attachment`（日常权限），`send` 加 `attachments`；`attachments` 表（迁移 0005）；`Body::Text` 加 `attachments`；文字附件写进给模型的消息，端点 `images: true` 时图片附上，`ModelClient::accepts_images`。D-31 的日常权限加这两个请求。只在假模型、假主机上测过 |
| 2026-11-28 | v0.39 | 新增 D-52（提议，backlog F-23 ⑩）：事件 `spend_changed`（一轮结束前、语义分派后）、`reports_changed`（员工的报告变了）、`schedules_changed`（不带内容）；`ReportInfo` 挪到运行时里定义。只在假模型、假主机上测过 |
| 2026-11-29 | v0.40 | 新增 D-53（提议，backlog F-23 ⑭）：`SpendToday.by_agent` 和新类型 `AgentSpend`（每一轮结束时按员工记一份，存在 `agents.<日期>`，只用来显示）；`list_model_slots`（管理权限）和新类型 `ModelEndpoint`、`ModelSlotInfo`，不带地址和密钥；`Agent` 加只读的 `tools_enabled`、`engine_kind`、`mcp_servers`。D-31 写上 `list_model_slots` 只给管理设备。只在假模型、假主机上测过 |
| 2026-11-29 | v0.41 | 新增 D-54（提议，backlog F-23 ⑪ 第二步）：`ThreadSummary.kind`（新类型 `ThreadKind`）；`list_threads` 默认不带小兵的对话，加 `include_sub_agents`、`agent_id`；是不是任务对话走迁移 0006 的索引 `tasks_by_thread`；小兵插话走现有的 `send`。只在假模型、假主机上测过 |
| 2026-11-29 | v0.42 | 新增 D-55（提议，backlog F-23 ④ 第二步）：岗位今天用到每日预算的 80% 时，要升级的那一轮只有协调员和重要度 ≥ 70% 的员工保留升级模型；岗位预算用满时推 `resource_contention`（新的 `kind: role_budget_cap`、`disposition: paused`、可选字段 `budget: RoleBudget`），预算又够用时推空队伍。D-47 的“还没做”跟着改。只在假模型、假主机上测过 |
| 2026-11-29 | v0.43 | 新增 D-56（提议，backlog F-23 ⑥ 第二步）：PDF、docx 上传时在子进程（`ip attachment-text`）里转成文字，存进 `attachments.text`（迁移 0007），员工的每一轮当文字附件交给模型；新的附件类型 docx；依赖 `lopdf`、`zip`、`roxmltree`。D-51 的“还没做”跟着改。只在假模型、假主机上测过 |
| 2026-11-29 | v0.44 | 新增 D-57（提议，backlog F-23 ⑪ 第三步）：`pause_agent`、`resume_agent`、`list_paused_agents`（日常权限）和新类型 `PauseState`；`stop_agent` 加 `cascade`，`StopOutcome` 加 `sub_agents`；`turn_cancelled` 加 `paused`；新事件 `agent_pause_changed`。暂停只在内存里。D-49 的“没做的”跟着改。v0.42 留给开着的 #99（D-55）。只在假模型、假主机上测过 |
| 2026-11-29 | v0.45 | 新增 D-58（提议，backlog F-23 ⑥ 第二步）：有工作目录的员工每一轮开始时把人发的附件写进 `<工作目录>/attachments/<附件 id>/<文件名>`，不跟着符号链接写到工作目录外面；内置循环的附件说明和外部引擎的输入写上路径。D-51 的“还没做”跟着改。只在假模型、假引擎上测过 |
| 2026-11-29 | v0.46 | 新增 D-59（提议，backlog F-23 ⑪ 第四步）：`Role.spawn_sub_agents`、`Role.max_sub_agents`（默认 3，1 到 10，协调岗位不能开）；工具 `spawn_sub_agent`（在线建一个临时小兵、派给他一个任务）；任务结项后自动收起临时小兵。v0.45 和 D-58 留给开着的 #102。只在假模型、假主机上测过 |
| 2026-11-29 | v0.47 | 新增 D-60（提议，backlog F-23 ⑫ 第 4 条）：`Role.squad_name`（可选，最多 24 个字，和岗位一起校验），App 小组卷帘用它当组名；小兵的进度用 `list_progress` 里小兵那一行、挂到组长名下，不加新接口。D-48 的“没做的”跟着改。只在假模型、假主机上测过 |
| 2026-11-29 | v0.48 | D-59 补一条：临时小兵和组长用同一个工作目录（真模型评测发现组长读不到小兵的报告），记下真模型评测的结果 |
| 2026-11-29 | v0.49 | 新增 D-61（提议，backlog F-23 ⑥ 第二步）：`delete_attachment`（管理权限）和事件 `attachment_deleted`；存储只留说明（迁移 0008），员工工作目录里的副本删掉，给模型的消息写“已经被管理员删除”；App 长按、控制台按钮删。D-51 的“还没做”跟着改。只在假模型、假主机上测过 |
| 2026-11-29 | v0.50 | 新增 D-62（提议，backlog F-23 ④ 第三步）：`resource_contention` 多两种：`rate_limited`（端点 429 时员工等着重试，`retrying`；模型客户端新的流事件 `RateLimited`）和 `budget_downgrade`（预算紧张这一轮退回默认模型，`downgraded`）；App 显示。D-55 的“还没做”跟着改。只在假模型、假主机上测过 |
| 2026-11-30 | v0.51 | D-59 补一条：`spawn_sub_agent` 的说明和派成功后的结果叫组长派完就结束这一轮、不要查进度或等着（真模型评测发现组长派完会用 `list_tasks`、`list_dir`、`sleep` 等着）；`ip eval` 加 `first_turn_no_tools` 检查。改之后用 `gpt-6-luna` 跑过，见 `docs/ip/evals/2026-11-30-sub-agent-turn-end/` |
| 2026-12-08 | v0.53 | 新增 D-64（提议，backlog E-17）：引擎写 `auth: subscription` 时用部署主人在主机上经 `ip subscription login` 用官方 CLI 登录的订阅，ip 不经手凭据；Claude Code 不加 `--bare`；订阅只为主人工作（`subscriptions.owner_ids`，顺着派活链查发起人）；`Engine` 加 `session_kind`、`owners`。只用假 CLI 测过 |
| 2026-12-08 | v0.54 | 新增 D-65（提议，backlog E-18）：`kind: antigravity`，ip 当 ACP 客户端调官方 `agy acp`，只用部署主人的订阅；权限请求按工作目录和 `access` 答；`ip subscription login|status|logout antigravity`。只用假 `agy` 测过。同一版还管到 Codex 自己的命令：岗位写了 `codex.shell(<前缀>*)` 时改走 `codex app-server`，规则写成 Codex 的命令规则、审批策略 granular，审批请求发卡片；只支持 API key（用自定义提供方读 `CODEX_API_KEY`），会话种类 `codex:approvals`。真 codex-cli 0.177.4 连假模型接口跑通过 |
| 2026-12-09 | v0.55 | 新增 D-66（提议，backlog E-19）：换了引擎、或两轮引擎之间有内置循环做过事时，引擎这一轮的输入前面放一份按对话记录整理的交接摘要（计划、改过的文件、测试和检查、最近的工具步骤、压缩摘要），员工之前的回复按先后放进对话记录；同一引擎续接自己的会话不交。`TurnContext::input` 的说明补一句。只用假引擎测过 |
| 2026-12-09 | v0.56 | 新增 D-67（提议，backlog E-20）：高危操作先问人。ip.yaml `action_approvals`（按岗位的工具规则、时限）；`ApprovalSubject` 加 `action_approval`；对上规则时这一轮停住发卡片，批准才执行，拒绝、超时不执行；管内置循环、经 `/mcp` 的调用、Claude Code 的权限提示（`--permission-prompt-tool mcp__ip__approve_action`）；`ip bench approvals`。只在假模型、假主机上测过 |
| 2026-12-09 | v0.57 | 新增 D-73（提议，backlog E-23）：Linux 上外部引擎进程包一层 bubblewrap（`sandbox.engines`、`sandbox.engine_read_paths`）；macOS 上内置 shell 用 `sandbox-exec`（`sandbox.mode: seatbelt`，`ip local init` 在 Mac 上写它）；Claude Code 打开自带的沙箱（`sandbox`、`allowed_domains`）；Q-04 的结论跟着改。v0.55、v0.56 留给同时在做的几个 PR。外层只在 CI 上用真 bwrap 测过，没用真引擎在外层里跑过 |
| 2026-12-10 | v0.58 | 新增 D-68（提议，backlog D-18）：多节点。`ip.yaml` 的 `hub:`、`node:`；加入码、节点令牌、`POST /node/join`、`GET /node/check`、`/node` 协议（`node_hello`、`welcome`、`call`、`result`、事件、`lagged`）；`/ws` 请求外层加可选的 `node`，新请求 `list_nodes`、`create_node_invite`、`rename_node`、`set_node_labels`、`revoke_node`，事件帧加 `node`，新帧 `node_changed`、`node_resync`，新类型 `NodeInfo`、`NodeInvite`、`NodeState`；`ip node`、`ip bench hub`。规格见 multi-node.md。只在一台机器上用假模型、假节点测过 |
| 2026-12-13 | v0.59 | D-68 第 2 步：节点状态（网页控制台的节点切换和节点页不改协议）。`/node` 新帧 `status`，`/ws` 新帧 `node_status`，`NodeInfo` 加可选的 `status`，新类型 `HostStatus`。只在一台机器上用假节点测过 |
| 2026-12-13 | v0.60 | D-67 管到 Antigravity 自己的操作（backlog E-20 第一步，[#214](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/214)）：`session/request_permission` 规则放行后再比对 `action_approvals`（`antigravity.<kind>`），对上的发卡片等人；引擎接口 `TurnContext` 加 `actions`（`ActionGate`），ACP 客户端的 `on_request` 改成异步。只用假 `agy` 测过。同一版还管到 Codex 自己的命令：岗位写了 `codex.shell(<前缀>*)` 时改走 `codex app-server`，规则写成 Codex 的命令规则、审批策略 granular，审批请求发卡片；只支持 API key（用自定义提供方读 `CODEX_API_KEY`），会话种类 `codex:approvals`。真 codex-cli 0.177.4 连假模型接口跑通过 |
| 2026-12-14 | v0.61 | D-68 第 3 步：汇总和通知。`/ws` 请求的 `node` 可以写 `"*"`（只读的列表请求），新类型 `NodeReply`；`/node` 新帧 `alert`、`dismiss`，节点不再自己发 Web Push；`Alert` 加可选的 `node`，`AlertKind` 加 `node_offline`。只在一台机器上用假节点测过 |
