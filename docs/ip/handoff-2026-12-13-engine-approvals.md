# 交接：外部引擎自己的操作走审批卡片（2026-12-13）

> 下文保留 12 月 13 日的实现状态。后续已支持 Codex 独立订阅岗位。当前审批策略、真实账号结果和限制见[12 月 30 日验收记录](acceptance-2026-12-30-engine-approvals.md)。

> 给另一位工程师和他的 Claude 读。维护者 2026-12-13 让这边做 [#214](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/214)（backlog E-20 剩下的部分），接着 #215（D-67 审批卡片）往下。以仓库为准；这份只说这边做了什么、为什么这样做、接下来是什么。

## 1. 起点

- D-67（#215）已经管到内置循环的全部工具、外部引擎经 `/mcp` 的调用、Claude Code 自己要人批准的操作（`--permission-prompt-tool`）。没管到的是 Codex 自己的命令和 Antigravity 自己的操作。
- 都在 [#220](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/220) 里，分两个提交：第一个是引擎问人的接口加 Antigravity，第二个是 Codex（换成 app-server 协议，改动大，可以单独看）。这个会话只能推一个分支，所以没拆成两个 PR。动外部引擎，是敏感路径，要一位工程师读过再合并。
- 规格在 `docs/ip/m2-spec.md` D-65、D-67（v0.60）。

## 2. 第一个提交：接口和 Antigravity

| 地方 | 改了什么 |
| --- | --- |
| `crates/ip-runtime/src/engine.rs` | 新 trait `ActionGate`：`needs(工具名, 参数)` 比对规则，`ask(工具名, 参数)` 发卡片等人，批准回 `Ok(批准人)`，拒绝、超时回 `Err(原因)`。`TurnContext` 加 `actions: Option<&dyn ActionGate>`，岗位没配规则时为 `None` |
| `crates/ip-runtime/src/agent.rs` | `EngineGate`：拿这个岗位的 `Rules`，`ask` 直接调 `Shared::ask_action`（和内置循环、`/mcp` 用同一套卡片、等待、超时）。卡片挂在这一轮的对话上 |
| `crates/ip-engines/src/acp.rs` | `Client::on_request` 改成返回 future，这样答权限请求时能等人 |
| `crates/ip-engines/src/antigravity.rs` | 记下每个工具调用的 `rawInput` 和标题；`session/request_permission` 先按原来的权限规则答，放行的再用 `antigravity.<kind>` 比对规则，对上的先把攒着的回复写进对话再问人。`rule_args` 拼比对用的参数 |
| `crates/ip-server/src/engine_tests.rs` | `fixture_approving`（带规则的夹具）、`turn_answering`（一轮里按顺序答卡片）；假 `agy` 加了 `exec` 场景（`git push` 和 `ls` 两条命令） |

几个取舍：

- **引擎在进程内问，不走 `/mcp`。** Claude Code 走 `/mcp` 是因为是它自己来调权限提示工具；Antigravity 和 Codex 的审批请求是发给 ip（客户端）的，直接在进程里问更简单，也不用为它签令牌。
- **问人只多一道关，不放宽。** 原来的权限规则拒绝的（工作目录外、只读岗位的写、没开 `network` 的抓取）照旧直接拒绝，不发卡片。
- **工具名和记进对话的一样**（`antigravity.execute`），维护者在对话里看到什么就照着写规则。
- **拒绝的原因进不了 `agy`。** ACP 的回复只有选哪个选项，没有附言；原因记在这一轮的提醒（`warnings`）里，对话里能看到 `agy` 自己报的“被拒绝”。
- **等人时这一轮的时限照算。** 默认等人 15 分钟、一轮 30 分钟，等太久这一轮会超时终止，卡片留着，之后再选只记一句（D-67 原有行为）。

验证：只用假 `agy`（Python 脚本说 ACP）测过，批准、拒绝、2 秒超时各一轮，`ls` 不发卡片，第一轮的回复在工具调用之前写进对话。没在真的 `agy` 上跑过。

## 3. 第二个提交：Codex

`codex exec` 下没人能答 Codex 的审批，所以岗位规则里有 `codex.shell(…)` 时，这个岗位改用 `codex app-server`。没写这种规则的 Codex 岗位照旧走 `codex exec`，原来的路径一行没改。

先用真的 codex-cli 0.177.4 加一个假的 Responses 接口（本机 Python，不调真模型）把做法核对了一遍，再写代码。核对出的几件事：

- 线上不要求 `"jsonrpc"` 字段，带上也认，所以 ACP 的 `Conn` 两边共用（加了 `serve`：`turn/start` 马上回复，之后靠通知推进，等 `turn/completed`）。
- `thread/start` 里直接给 `approvalPolicy: {granular: …}` 要 `experimentalApi`；放在命令行的 `-c approval_policy=…` 不要。
- granular 策略 `rules=true, sandbox_approval=false`：只有对上命令规则（`$CODEX_HOME/rules/*.rules` 里 `decision = "prompt"`）的命令来要批准；批准后照样在 Codex 的沙箱里跑（工作目录外建文件被挡住了）；回 `decline` 时这条命令记成 declined，这一轮接着做（请求里的 `availableDecisions` 只列了 `accept`、`cancel`，但 `decline` 照样认）。
- 读源码（`codex-rs/core/src/tools/sandboxing.rs`、`exec_policy.rs`）确认：`untrusted` 策略下批准的命令在沙箱失败后会再来要“不带沙箱重跑”，自动放行就等于关掉沙箱，所以没用 `untrusted`。
- stdio 的 app-server 不认 `CODEX_API_KEY`（`AuthManager::shared_from_config(…, false)`）。用 API key 时加了一个从这个环境变量读 key 的提供方 `ip_openai`，不调登录接口、不把 key 写进文件。

| 地方 | 改了什么 |
| --- | --- |
| `crates/ip-engines/src/codex_app.rs`（新） | 规则换成命令前缀（`shell_prefixes`）、写规则文件、`codex app-server` 的一轮（`drive`）、条目写进对话、答审批请求 |
| `crates/ip-engines/src/codex.rs` | `CodexEngine::asking(…, rules)`；有前缀时写规则文件、走 app-server；`check_rules`（订阅时拒绝）；会话种类 `codex:approvals`；`-c mcp_servers…` 抽成 `mcp_args` |
| `crates/ip-engines/src/acp.rs` | `Conn::serve`、`Client::done`，读一条消息的逻辑抽成 `next` |
| `crates/ip-server/src/app.rs`、`config.rs` | 造 Codex 引擎时带上这个岗位的规则；启动时校验 Codex 岗位的规则 |
| `crates/ip-server/src/engine_tests.rs` | 假 `codex app-server`（Python）的测试；默认不跑的真 Codex 测试 `real_codex_command_approvals_ask_a_human`（`IP_TEST_CODEX=$(which codex) cargo test -p ip-server real_codex -- --ignored`，要 python3） |

几个取舍，审的时候请看：

- **只能按命令前缀问。** Codex 的命令规则是按词前缀比的，`codex.shell(git push*)` 换成 `["git", "push"]`。中间带 `*`、不带括号、`codex.edit(…)` 启动时就拒绝，说清楚为什么，不悄悄放过。
- **用订阅的 Codex 还不行。** 订阅时所有员工共用主人的 `CODEX_HOME`，规则文件会被别的岗位读到；别的岗位走 `codex exec`（`never`）时，对上规则的命令会被 Codex 直接拒掉。想到的办法：每个员工单独的 `CODEX_HOME` 但共用登录（`auth.json` 刷新时是改名替换，软链接会断），或者等 Codex 支持按会话传规则。先在启动时拒绝。
- **每次来要批准都发卡片，不再用我们的通配比一遍。** 规则文件只有这个岗位的规则（员工自己的 `CODEX_HOME`），来要批准的一定是对上了的。
- **会话种类分开。** 用 API key 时提供方变成 `ip_openai`，Codex 续接别的提供方的会话会报 `modelProviderMismatch`，所以记成 `codex:approvals`，加了规则以后的第一轮开新会话（D-66 的交接摘要照给）。
- **app-server 一轮结束后不会自己退出**，靠 `GroupGuard` 整组终止。

验证：假 `codex app-server` 测试（批准、拒绝并续接、超时）；真 codex-cli 0.177.4 连假模型接口，拒绝时 `touch approved.txt` 没执行、批准时执行了。没有连过真的 OpenAI（`ip_openai` 提供方的写法是照源码和文档写的）。

## 4. 还没做的

- 用订阅的 Codex 先问人（见上）；Codex 改文件先问人。
- 卡片只批准这一次，没有“以后都批准”。Codex 的 `acceptForSession`、ACP 的 `allow_always` 都能接上，但要想清楚“以后”管多宽，留给维护者定。
- 进程重启后那一轮没了，操作没执行（D-67 原样）。
- 真的 `agy` 没跑过；Codex 的 `ip_openai` 提供方没连过真的 OpenAI。
