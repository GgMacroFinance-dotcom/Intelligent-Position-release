# 交接：多节点第 2 到 4 步（2026-12-13、14）

> 给另一位工程师和他的 Claude 读。维护者 2026-12-13 让这边接着 #217 往下做，做完写交接。以仓库为准；这份只说这边做了什么、为什么这样做、接下来是什么。

## 1. 起点和 PR

- 接的是 [#216](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/216)（backlog D-18，多节点，一共 5 步）。第 1 步 [#217](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/217) 已合并。
- 第 2 步先开在 [#218](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/218)，目标分支是 #217 的分支；#217 先合了，#218 后合，结果只进了 #217 的旧分支，没进 `main`。同样的 4 个提交重新开在 [#219](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/219)（目标 `main`）。
- 第 3 步在 [#221](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/221)，已合并（合 main 时 m2-spec 改成 v0.61，v0.60 被 #220 用了）。
- 第 4 步在 #221 之后的新 PR 里，从合并后的 main 开出来。
- 这边的会话只能推 `claude/project-thread-cd2ufd` 一个分支，所以每一步是一个 PR、里面按提交分开。

## 2. 第 2 步第一个提交：节点状态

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

## 3. 第 2 步第二个提交：网页控制台

规格写进了 `docs/ip/multi-node.md` 第 7 节。没改协议、没动敏感路径，只改了 `rust/web/src/`。

| 地方 | 改了什么 |
| --- | --- |
| `client.js` | `client.node`（null 是总控自己）：请求外层带上它；事件帧按 `node` 过滤，只交出正在看的节点的；新的 `onNode` 收 `node_changed`、`node_status`；正在看的节点的 `node_resync` 当 `lagged` |
| `app.js` | `route()`、`link()`：地址 `#/<页>` 是总控自己，`#/n/<节点>/<页>` 是别的节点，站内链接都用 `link()` 拼；`hashchange` 时节点变了就 `switchNode()`（清空这个节点的状态、`loadAll()` 重拉）；顶栏 `nodeSwitch()`；“节点”页 `renderNodes()`（列表、CPU / 内存 / 磁盘、加入码、改名、标签、吊销）；`loadAll()` 多拉一次 `list_nodes`，旧服务没有就当单台主机 |
| `style.css` | 顶栏的节点选择框 |

几个取舍：

- **“节点”页是总控自己的页**，地址固定 `#/nodes`，不带节点；从别的节点点过去不换节点，顶栏还显示原来那个。
- **设备、通知这些总控的请求也照带 `node`**：服务端 `node_wire::hub_local` 本来就忽略，客户端不用再分一份清单。
- **“新建员工时先选节点”没做**：网页控制台没有新建员工的界面（在 App 里），挪到第 4 步和 App 一起做，multi-node.md 第 7、10 节写了。
- 节点页的 CPU 等数 60 秒没更新就变灰；`node_status` 只在看节点页时才整页重绘。

## 4. 第 3 步：汇总和通知

规格写进了 `docs/ip/multi-node.md` 第 4.1、4.2、7、10、13 节和 `docs/ip/m2-spec.md` D-68（v0.61）。动到 `hub/`、`node_link.rs`、`node_wire.rs`、`notify.rs`、`webpush.rs`、`ws.rs`，都在敏感路径清单里，要工程师读。

| 地方 | 改了什么 |
| --- | --- |
| `node_wire.rs` | `NodeFrame::Alert { alert }`、`Dismiss { tag }`；`node_tag(node, tag)` 拼 `node:<id>:<tag>`；`ALL_NODES = "*"`；`fanout_allowed()`：哪些请求能发给所有节点（只读的 7 个列表）；`NodeReply { node, ok, data?, error? }` |
| `ws.rs` | 请求的 `node` 是 `*` 时走 `fanout()`：`hub.list()` 里每个节点同时问（总控自己 `dispatch`，别的 `forward`，各自照常查设备权限），`join_all` 等齐，回 `NodeReply[]`。不是总控、或者请求不在白名单里，直接报错 |
| `notify.rs` | `Alert` 加可选的 `node`（并且能反序列化，节点发上来要用），`AlertKind::NodeOffline`；`Notifier::send(Outgoing)`，总控转节点的通知和撤销都走它，各设备的通知设置、Web Push 照常 |
| `node_link.rs` | 收到 `welcome` 后订阅本机的通知，`alert`、`dismiss` 发成帧；断开期间的不补发 |
| `app.rs` | 配了 `node:` 的主机不启动 Web Push（`start_notifications`），免得手机收两遍 |
| `hub/session.rs` | 收 `alert`、`dismiss`：令牌桶限速（平均每秒 1 条、一下子 30 条，多的丢、一分钟记一次警告、不断开）；标题、正文、标签按字符截到 120、400、200；标签加节点前缀，标题前加 `【节点名】`，打上 `node`，时间换成总控的 |
| `hub/mod.rs` | `watch_offline`：节点断开后等 60 秒（`OFFLINE_ALERT_AFTER_SECS`，测试里可改），还离线、没被吊销就发“需要我”级别的 `node_offline` 通知（标签 `node:<id>:offline`，不带 `node`）；`back_online` 撤掉 |
| `webpush.rs` | 推给 Service Worker 的内容带 `node` |
| `ip-cli/src/bench/hub.rs` | `ip bench hub` 加一项：`node: "*"` 的 `list_agents`（总控和节点各 20 位员工），和只问总控比多出来的中位数，上限 5 毫秒 |
| `web/src/client.js` | `requestAll(request)`：发 `node: "*"`，回 `NodeReply[]` |
| `web/src/app.js` | 节点页“全部节点”一览（`nodeOverviewCard`）：等审批、没做完的任务、卡住的、今天花费，合计一行，第一次打开时拉、点“刷新”重拉；点通知时先换到那个节点（`openAlert(thread, node, tag)`），节点离线的通知去节点页 |
| `web/src/sw.js` | 通知数据带 `node`；点开时新窗口去 `#/n/<节点>/chat/<对话>`，离线通知去 `#/nodes` |
| 类型 | `web/src/types` 重新导出（`Alert`、`AlertKind`、`Envelope`、新 `NodeReply`），`wire.dart` 重新生成 |

几个取舍：

- **协议版本没加一。** 第 2 步的总控不认 `alert`、`dismiss`，走 `odd` 记警告、不断开；但这样节点的通知就丢了（节点已经不自己推了）。总控和节点一起升级就没事；混着跑时只是少了节点的通知，不影响别的。
- **节点通知不补发。** 断开期间的通知丢掉，和本机控制台断线时一样；要补发得给通知编号，没做。
- **限速超了是丢，不是断开。** 事件超速会断开节点，通知不会：通知少几条不要紧，断开会连带事件重放。
- **离线通知不带 `node`**：带了的话点开会换到那个离线节点，什么都拉不到。客户端按标签 `node:<id>:offline` 认出它，去节点页。
- **“全部节点”一览不跟着事件更新**，只在打开和点“刷新”时拉，免得每个节点的每个事件都触发三次 `*` 请求。
- **`*` 只开放只读列表**，写的请求（建员工、发消息）照旧一个节点一个节点发，人选节点。

## 5. 第 4 步：部署文档和 App

没改协议，没动 Rust。规格写进 `docs/ip/multi-node.md` 第 7、10、13 节。

| 地方 | 改了什么 |
| --- | --- |
| `docs/ip/deploy-docker.md` | 新的一节“多台主机接同一个控制台”：总控加 `hub:`、反向代理转 `/node`（nginx 写法）、生成加入码；节点 `ip node join`（Docker 里打印令牌和 `node:` 一段，人写到宿主机上）、`ip check`；控制台和 App 怎么用；吊销和拿掉；注意事项 |
| `apps/flutter/lib/src/protocol/models.dart` | `NodeChangedFrame`、`NodeResyncFrame`、`NodeStatusFrame`（之前当认不出的帧）；`EventFrame.node`、`Alert.node`；`kLocalNode` |
| `apps/flutter/lib/src/protocol/client.dart` | `IpClient.node`：请求带上；事件按节点过滤（序号照记）；`nodeFrames`；正在看的节点 `node_resync` 当 `lagged`；`listNodes()` |
| `apps/flutter/lib/src/app_state.dart` | `nodes`、`node`、`hasNodes`、`nodeName()`、`switchNode()`；`_loadAll` 拉 `list_nodes`（旧主机没有就当单台）；节点帧更新列表；点通知时按 payload 先换节点 |
| `apps/flutter/lib/src/notifications.dart` | `alertPayload()`、`parseAlertPayload()`：节点通知的 payload 是“节点 id + 换行 + 对话 id” |
| `apps/flutter/lib/src/ui/shell/node_picker.dart`（新） | 节点下拉框，设置“通用”和新建 Bot 对话框用 |
| `apps/flutter/lib/src/l10n/en.dart` | 新文字的英文 |
| `apps/flutter/test/nodes_test.dart`（新） | 7 个测试，见第 6 节 |

几个取舍：

- **新建 Bot 选节点就是换节点**：对话框里的下拉框直接调 `switchNode()`，岗位列表跟着换成那个节点的，Bot 建在那里。不另外维护一份“建在哪”的状态，免得建好以后星图上看不到。
- **App 里没有节点页和一览**：手机上看节点状态、发加入码不常用，留在网页控制台。
- **锁屏推送点开不换节点**：`push/` 那条路的 payload 只有对话 id，要带节点得改推送中转的格式，没做；系统通知（App 在后台、连着时弹的）会换。
- **节点选择不存盘**：App 重启后回到总控自己。要记住的话存到 `HostEntry`，没做。

## 6. 测过什么（都只在一台机器上，模型都是假的）

第 2 步：

- `host_status` 单元测试 7 个：CPU 两次取样、计数倒退、内存、数据目录不存在时往上找、对不上的数被去掉。
- `hub::tests::node_status_reaches_consoles_and_the_node_list`：假节点报状态 → 控制台收到 `node_status`；一秒内再报的丢掉；格式不对的忽略；`list_nodes` 带状态；总控自己的在 `local` 上；离线后不带。
- `node_link::tests::reports_host_status_after_welcome_and_then_periodically`：节点连上假总控后马上报、之后按间隔报。
- 控制台：本机起一个总控和一个节点（两个 `ip serve`、同一个 PostgreSQL 的两个 schema、假的模型 key、没发消息），无头 Chromium 走了一遍，步骤和结果见 multi-node.md 第 13 节。截图没进仓库。

第 3 步：

- `hub::tests::node_alerts_are_relayed_with_the_node_name`：假节点发通知 → 总控的通知里标题带节点名、标签带前缀、有 `node`；撤销也改了标签；一口气 40 条只转 28 到 31 条。
- `hub::tests::offline_nodes_raise_an_alert_that_is_withdrawn_when_they_return`：断开后发离线通知，连回来撤掉。
- `hub::tests::fanout_asks_the_hub_and_every_node`：`list_agents` 带 `*` 回总控、在线节点、离线节点三份，离线的 `ok: false`；写的请求报错。
- `node_link::tests::forwards_its_alerts_to_the_hub`：节点的通知和撤销发成帧。
- `ip bench hub --check`（release）：`*` 的 `list_agents` 中位数 0.64 毫秒，比只问总控多 0.41 毫秒；转发多 0.08 毫秒；事件约 7 万条每秒。都过。
- 控制台：本机一个总控、一个节点，无头 Chromium 看了一览（数对、离线那行是横线）、点节点名的跳转、离线 60 秒后的 `alert` 和重连后的 `dismiss`，见 multi-node.md 第 13 节最后一条。点系统通知后的跳转只过了类型检查。

第 4 步：

- `apps/flutter/test/nodes_test.dart`：单台主机和旧主机不带 `node`；换节点后请求都带 `node`、员工列表换成节点的，换回总控不带；事件只收正在看的节点的；节点帧更新列表；正在看的节点 `node_resync` 重拉；点节点通知先换节点；设置里的下拉框能换；payload 拆得回来。
- 这台机器装了和 CI 同版本的 Flutter（3.47.9），本地跑了 `flutter analyze --fatal-infos` 和整套 `flutter test`。
- 部署文档的步骤没在真实主机上走过。

第 2、3 步每一步都在本地（PostgreSQL 16）跑了 `cargo fmt --all --check`、`cargo clippy --all-targets --locked -- -D warnings`、`cargo test --locked`，Web 控制台 `tsc` 和 `node --test`，`dart run tool/gen_protocol.dart`、`dart format --page-width 120`。第 2、3 步时这台机器还没有 Flutter SDK，`flutter analyze`、`flutter test` 看的 CI。

## 7. 接下来（谁接都行，先在 #216 说一声）

1. 第 5 步：两台真云主机验收，要真机器和真模型 key。照 `deploy-docker.md` 的“多台主机接同一个控制台”走一遍，顺便看真浏览器的 Web Push、App 的系统通知点开能不能换到节点。
2. 可以以后做的：锁屏推送带节点、App 记住上次选的节点、App 里的节点页。

## 8. 顺手发现的

- `crates/ip-tools/src/jail.rs` 的 `EngineJail::bubblewrap` 用 `ip-engine-jail-check-<进程号>` 当检查目录，同一个进程里几次并发调用（比如并行跑的测试）共用这个目录，一个删掉时另一个报“Can't get type of source”。#218 第一次 CI 的 `engine_jail_keeps_program_installed_under_hidden_dir` 就是这样挂的，和多节点无关。第 2 步的提交四改了：目录名再加一个进程内自增的序号（`ip-tools` 是敏感路径，请一起读）。

## 9. 要人做的

- #219（第 2 步）、#221（第 3 步）已合并；动到的敏感路径（`hub/`、`node_link.rs`、`node_wire.rs`、`notify.rs`、`webpush.rs`、`ws.rs`、`ip-tools/src/jail.rs`）如果合并前没细读，有空补读一遍。
- 读第 4 步的 PR：动到 `apps/flutter/lib/src/protocol/client.dart`（敏感路径清单里“令牌与鉴权”一类，这次只在请求外层加 `node`、按节点过滤事件，没碰令牌）。
- 第 5 步要两台真主机和模型 key。
