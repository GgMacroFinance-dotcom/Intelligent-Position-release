# 交接：多节点第 2 步（2026-12-13）

> 给另一位工程师和他的 Claude 读。维护者 2026-12-13 让这边接着 #217 往下做，做完写交接。以仓库为准；这份只说这边做了什么、为什么这样做、接下来是什么。

## 1. 起点

- 接的是 [#216](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/216)（backlog D-18，多节点，一共 5 步）。第 1 步在 [#217](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/217)，CI 全绿，动到令牌与鉴权，**还在等一位工程师读代码再合并**。这边没改 #217 的分支，也没往上面推东西。
- 这边的分支 `claude/project-thread-cd2ufd` 从 #217 的分支头（`9c72731`）开出来，PR 的目标分支是 #217 的分支。#217 合并以后，把这个 PR 的目标改成 `main`（GitHub 上改 base 就行，差异只剩这边的提交）。
- 第 2 步拆成两个 PR：**先节点状态（这个 PR）**，再控制台界面（下一个 PR）。原因：界面要用到节点状态的类型，后端先定下来；一个 PR 一件事。

## 2. 这个 PR 做了什么：节点状态

规格写进了 `docs/ip/multi-node.md` 第 4、5、10、13 节和 `docs/ip/m2-spec.md` D-68（v0.59）。

| 地方 | 改了什么 |
| --- | --- |
| `crates/ip-server/src/host_status.rs`（新） | `HostStatus` 类型和取样器 `Sampler`：CPU 是两次取样之间忙的比例（`/proc/stat`），内存是 `MemTotal − MemAvailable`（`/proc/meminfo`），磁盘是数据目录所在文件系统（`nix` 的 `statvfs`，已用算法和 `df` 一样）。macOS 没有 `/proc`，CPU 和内存没有值，磁盘有。`sanitized()` 给总控用：时间换成总控的，去掉对不上的数 |
| `node_wire.rs` | `NodeFrame::Status { status }`（节点 → 总控）；`NodeInfo` 加可选的 `status` |
| `protocol.rs` | `ServerFrame::NodeStatus { node, status }`（总控 → 控制台） |
| `node_link.rs` | 节点启动时先取一次样垫底；收到 `welcome` 后马上报一次，之后每 15 秒一次（`Delays.status_first`、`status_every`，测试里可调） |
| `hub/session.rs` | 收 `status` 帧：比 1 秒还密的丢掉（`MIN_STATUS_GAP`），记在连接上，推 `node_status` |
| `hub/mod.rs` | 总控自己每 15 秒取样（`spawn_local_status`），`list_nodes` 里 `local` 和在线节点带最近一次的状态；节点离线后不带 |
| `app.rs`、`lib.rs` | `App.data_dir`（量磁盘用，不按配置启动时用当前目录）；`ip serve` 启动时 `start_hub_status()` |
| `web/src/types`、`apps/flutter/.../wire.dart` | 重新导出、重新生成；`models.dart` 把 `node_status` 和另外两个节点帧一样先当认不出的帧忽略（App 的节点切换在第 4 步） |

几个取舍：

- **协议版本没加一。** 第 1 步的总控收到 `status` 帧会走“不认识的帧类型”，只记一条警告、不断开（`hub/session.rs` 的 `odd`），所以新节点连旧总控照样能用。
- **不存历史**，只有当前值（multi-node.md 第 11 节写了不做）。
- **取样是同步读文件**，15 秒一次，读两个很小的 `/proc` 文件和一次 `statvfs`，不在热路径上，没加 `ip bench` 项。如果你觉得数据目录在网络盘上时 `statvfs` 可能卡住，可以挪到 `spawn_blocking`。
- **CPU 用整数百分比（`u8`）**，这样 `NodeInfo` 还能派生 `Eq`。

## 3. 测过什么（都只在一台机器上，假节点、假总控）

- `host_status` 单元测试 7 个：CPU 两次取样、计数倒退、内存、数据目录不存在时往上找、对不上的数被去掉。
- `hub::tests::node_status_reaches_consoles_and_the_node_list`：假节点报状态 → 控制台收到 `node_status`；一秒内再报的丢掉；格式不对的忽略；`list_nodes` 带状态；总控自己的在 `local` 上；离线后不带。
- `node_link::tests::reports_host_status_after_welcome_and_then_periodically`：节点连上假总控后马上报、之后按间隔报。
- 本地（PostgreSQL 16）：`cargo fmt --all --check`、`cargo clippy --all-targets --locked -- -D warnings`、`cargo test --locked` 全过；Web 控制台 `tsc` 和 `node --test` 过；`dart run tool/gen_protocol.dart --check` 过。没跑 `flutter analyze`、`flutter test`（这台机器没有 Flutter SDK），等 flutter CI。

## 4. 接下来（这边打算做的，你那边要接也行，先在 #216 说一声）

1. **第 2 步的控制台界面**（下一个 PR，不动敏感路径）。`rust/web/src/app.js`：
   - 顶栏加节点切换，只有 `list_nodes` 回的不止 `local` 时才显示；选中的节点存在地址里 `#/n/<节点>/...`，所有请求外层带 `node`。
   - “节点”页：列表（状态、版本、主机名、员工数、CPU / 内存 / 磁盘、最后在线）、生成加入码（显示一次）、改名、改标签、吊销；听 `node_changed`、`node_status`、`node_resync`。
   - 事件帧带 `node` 时只给当前选中的节点那页用；`node_resync` 时重新拉那个节点的列表。
   - 新建员工时先选节点。
2. 第 3 步（`node: "*"` 汇总、通知带节点名、推送只从总控发）动到推送，要工程师读代码。
3. 第 4 步 App 的节点切换、第 5 步两台真云主机验收，要真机器和真模型 key。

## 5. 要人做的

- 读 #217 的代码（令牌与鉴权），合并。
- 读这个 PR：动到 `hub/`、`node_link.rs`、`node_wire.rs`，都在 `rust/CONTRIBUTING.md` 的敏感路径清单里（这次没碰令牌和鉴权的逻辑，只加了一种帧）。
