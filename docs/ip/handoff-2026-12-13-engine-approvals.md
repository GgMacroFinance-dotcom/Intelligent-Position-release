# 交接：外部引擎自己的操作走审批卡片（2026-12-13）

> 给另一位工程师和他的 Claude 读。维护者 2026-12-13 让这边做 [#214](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/214)（backlog E-20 剩下的部分），接着 #215（D-67 审批卡片）往下。以仓库为准；这份只说这边做了什么、为什么这样做、接下来是什么。

## 1. 起点

- D-67（#215）已经管到内置循环的全部工具、外部引擎经 `/mcp` 的调用、Claude Code 自己要人批准的操作（`--permission-prompt-tool`）。没管到的是 Codex 自己的命令和 Antigravity 自己的操作。
- 这边分两个 PR：第一个是引擎问人的接口加 Antigravity；第二个是 Codex（要换成 app-server 协议，改动大，单独审）。都动外部引擎，是敏感路径，要一位工程师读过再合并。
- 规格在 `docs/ip/m2-spec.md` D-65、D-67（v0.60）。

## 2. 第一个 PR：接口和 Antigravity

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

## 3. 第二个 PR：Codex

还在做，做完补在这里。

## 4. 还没做的

- 卡片只批准这一次，没有“以后都批准”。
- 进程重启后那一轮没了，操作没执行（D-67 原样）。
