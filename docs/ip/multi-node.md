# 多节点：多台主机接同一个控制台

> 2026-12-10 维护者提出：多台云 Linux 主机各跑一套 I.P. 内核，接到同一个 UI 控制面板上。backlog D-18，[#216](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/216)。
> 这份文档是这件事的规格和使用说明，接口的约定也记在 [m2-spec.md](m2-spec.md) D-68。代码在 `rust/crates/ip-server/src/hub/`（总控）、`node_link.rs`（节点连总控）、`node_wire.rs`（两边共用的帧和常量），命令在 `rust/crates/ip-cli/src/node.rs`。

## 1. 是什么

一台跑 `ip serve` 的主机在 `ip.yaml` 里打开 `hub:`，就成了**总控**。其余主机是**节点**：用一次性的加入码换一个节点令牌，然后主动连总控。控制台和 App 只连总控，在总控上切换看哪个节点。

```text
              浏览器、App
                   │ https://hub.example.com（/ws，原来的设备令牌）
┌──────────────────▼──────────────────────────────┐
│ 总控：ip serve，ip.yaml 里打开 hub:                │
│  自己也是一个节点，id 是 local                     │
│  节点表、加入码、节点令牌（只存哈希）、转发、       │
│  设备、通知、推送                                  │
└──────▲─────────────────────▲────────────────────┘
       │ wss://…/node        │ wss://…/node
       │ Bearer ipn_…        │ Bearer ipn_…
┌──────┴──────────┐   ┌──────┴──────────┐
│ 节点 A：ip serve │   │ 节点 B：ip serve │   …
│ 员工、数据库、   │   │ 员工、数据库、   │
│ 团队上下文都在   │   │ 团队上下文都在   │
│ 自己这台         │   │ 自己这台         │
└─────────────────┘   └─────────────────┘
  节点不开入站端口，只往外连总控
```

- 总控只需要一个公网 HTTPS 地址，按 [deploy-docker.md](deploy-docker.md)“安全上的取舍”放在反向代理后面。代理要把 `/node` 的 WebSocket 升级和 `/node/join`、`/node/check` 也转过去，和 `/ws` 一样。
- 节点不开入站端口、不要域名和证书。
- 每个节点照旧是一套完整的 I.P.：自己的数据库、员工、定时任务、团队上下文。总控只转发请求和事件，节点的员工、对话、任务都存在节点自己的数据库里。

## 2. 为什么这样连

另一种做法是控制台直接连 N 台主机。比较：

| | 总控 + 节点（选的） | 控制台直连每台主机 |
| --- | --- | --- |
| 节点要开的端口 | 不开，节点往外连 | 每台都要开 HTTPS 端口 |
| 域名和证书 | 只有总控要 | 每台都要 |
| 登录 | 一个地址，配对一次 | 每台各配对一次 |
| 节点列表和状态 | 总控统一记 | 每个客户端各记一份 |
| 通知和推送 | 从总控一处发 | 每台各发，同一件事可能推几遍 |
| 以后跨节点的功能 | 放在总控上 | 没有地方放 |
| 单点 | 总控停了控制台就看不到节点；节点上的员工照常干活 | 没有单点 |
| 延迟 | 多一跳，目标每个请求多不到 5 ms（`ip bench hub`） | 没有多的一跳 |

## 3. 注册和鉴权

### 3.1 加入

1. 在总控上生成加入码：控制台“节点”页，或 `ip node invite --config ip.yaml --name 北京-1 --label region=北京`。加入码是 `ipj_` 加 uuid v4（约 122 位随机），只能用一次，10 分钟内有效。比设备配对码（2 分钟）长，因为要 ssh 到另一台机器上粘贴。总控配了 `hub.public_url` 时，同时给出要在节点上运行的整条命令。
2. 在节点上运行 `ip node join <总控地址> <加入码> --config ip.yaml`。它调 `POST /node/join`，正文 `{code, hostname}`，回 `{node_id, token, name, hub_name}`。
3. `ip node join` 在 `ip.yaml` 末尾加上 `node:` 一段（只写令牌放在哪个环境变量里），令牌写进密钥文件（`--secrets`），没给密钥文件时打印一次。加入码这时已经用掉了，所以 `ip.yaml` 写不进去（比如 Docker 部署里是只读挂载的）时不报错，把要加的那一段打印出来让人自己加；密钥文件写不进去时先把令牌那一行打印出来再报错。
4. 重启节点上的 `ip serve`，它就连上总控。

一个有效期内猜错 10 次加入码，作废所有待用的加入码。

### 3.2 节点令牌

- `ipn_` 开头，总控只存 SHA-256。
- 节点把令牌放在密钥文件里：Docker 部署是 `.env`，本机运行环境是 `~/.ip/secrets.env`（0600）。`ip.yaml` 里只写环境变量名（`node.token_env`）。
- 节点连 `/node` 时带 `Authorization: Bearer ipn_…`。
- `GET /node/check`（带节点令牌）回 `{node_id, name, hub_name, protocol}`，`ip check` 用它确认令牌有效、总控连得上，不打断正连着的连接。令牌无效回 401。
- 这一版不做换令牌。

### 3.3 吊销

在控制台“节点”页吊销。总控删掉这个节点的记录，正连着的连接用关闭码 4401 关掉。节点收到 4401（或握手时 401）后不再快速重连，改成每 10 分钟试一次，日志里写明被吊销了。要重新加入得在总控上再生成加入码。

### 3.4 挡住浏览器

`/node/join`、`/node/check`、`/node` 只给节点程序用。浏览器发的请求总带 `Origin`，所以带 `Origin` 的一律拒绝，别的网页借浏览器连不上来。

## 4. 协议

### 4.1 总控和节点之间（`/node`）

WebSocket，JSON 帧，协议版本 `NODE_PROTOCOL = 1`，只有不兼容的改动才加一。

| 方向 | 帧 | 内容 |
| --- | --- | --- |
| 节点 → 总控 | `node_hello` | 连上后的第一帧：`{protocol, version, epoch, latest_seq, hostname, agents}` |
| 总控 → 节点 | `welcome` | `{node_id, name, hub_name, resume_from}` |
| 总控 → 节点 | `call` | 转发一个请求：`{call_id, caller: {name, scope}, request}` |
| 节点 → 总控 | `result` | `{call_id, ok, data}` 或 `{call_id, ok, error}` |
| 节点 → 总控 | 事件帧 | 节点自己 `/ws` 的事件帧原样发：`{"type":"event","seq":N,"event":{…}}` |
| 节点 → 总控 | `lagged` | 节点从 `resume_from` 补不上了 |
| 节点 → 总控 | `status` | 节点的 CPU、内存、磁盘（第 2 步）：`{status: HostStatus}`，`welcome` 后马上发一次，之后每 15 秒一次 |
| 节点 → 总控 | `alert` | 节点自己的一条通知（第 3 步）：`{alert: Alert}`，和节点 `/ws` 的 `alert` 帧一样 |
| 节点 → 总控 | `dismiss` | 撤掉节点之前发的一条通知（第 3 步）：`{tag}` |

- **事件**：总控把节点的事件换成自己的序号，写进自己的事件日志（m2-spec D-29），加上 `node` 再推给控制台。控制台断线重连、补发都照 D-29，不用管节点。
- **重连补发**：总控记着每个节点的 `epoch` 和收到的最后一个序号。节点重连时 `epoch` 对得上，`welcome.resume_from` 给出从哪个序号之后补；节点补不上就发 `lagged`，总控给控制台发 `node_resync {node}`，控制台重新拉这个节点的列表。
- **握手**：节点连上后 10 秒内要发 `node_hello`，否则总控用 1008 关掉。同一个节点又连上来时，总控用 4409 关掉旧的连接，留新的。
- **心跳**：总控每 15 秒 ping 一次，45 秒没收到节点的任何帧就算离线、断开连接。节点这边 60 秒没收到总控的任何帧也当连接断了，重连。
- **节点重连**：从 1 秒起每次加倍，最多 30 秒。被吊销时见 3.3。
- **版本不兼容**：`protocol` 和总控不同时，总控用关闭码 4426 关掉连接，不转发请求；节点页显示“版本不兼容”（`incompatible`），写明要升级哪一边。节点 10 分钟后再试。
- **上限**：单帧最大 16 MiB（够放一个最大的附件）；每个节点的事件平均每秒最多 1000 条、一下子最多 5000 条，超了总控用 1008 断开这个节点（节点照常重连、补发），不会拖垮总控和别的节点。格式不对的帧忽略，同类的一分钟只记一次日志。
- **通知**（第 3 步）：节点 `welcome` 后订阅自己的通知，把每条 `alert`、`dismiss` 发给总控；节点自己不再发 Web Push（`app.rs` 的 `start_notifications` 在配了 `node:` 时不启动推送）。总控收到后：限速（平均每秒 1 条、一下子最多 30 条，多的丢掉、一分钟记一次警告，不断开）；标题、正文、标签各截到 120、400、200 个字；标签改成 `node:<节点 id>:<原标签>`，免得和别的节点、总控自己的撞；标题前面加 `【节点名】`；打上 `node`，时间换成总控的；然后交给总控自己的通知，照各设备的通知设置推给控制台和 App、发 Web Push。第 2 步的总控不认这两种帧，忽略并记警告，所以协议版本不用加一。
- **节点离线通知**（第 3 步）：节点断开后 60 秒还没连回来（也没被吊销），总控发一条“需要我”级别的通知“节点「名字」离线了”，标签 `node:<节点 id>:offline`，不带 `node`（点开去节点页）；连回来时撤掉。
- **超时**：转发的请求 30 秒没回就报错（`hub.call_timeout_secs` 可改），上传附件固定 120 秒。节点离线时马上报错，不排队。

### 4.2 控制台和 App 的 `/ws`（新增的部分）

都是向后兼容的加法，`/ws` 的协议版本还是 1。

- **请求外层加可选的 `node`**：省略或写 `local` 是总控自己，别的值由总控转给那个节点。设备、通知、推送和节点管理的请求总在总控上处理，带了 `node` 也忽略（`node_wire::hub_local`）。节点收到转来的这类请求一律拒绝。
- **`node: "*"`（第 3 步）**：只读的列表请求（`list_agents`、`list_roles`、`list_threads`、`list_tasks`、`list_approvals`、`list_reports`、`spend_today`，见 `node_wire::fanout_allowed`）可以一次问总控和所有节点。总控并发发出去，回 `NodeReply[]`：`{node, ok, data?, error?}`，总控自己（`local`）排第一，之后按节点列表的顺序；离线、超时、出错的节点那份 `ok` 为 `false`、带 `error`，不影响别的节点。别的请求、或者不是总控的主机收到 `*`，直接报错。
- **新请求**：
  - `list_nodes`：日常权限能用。回 `NodeInfo[]`，总控自己排第一个。没打开总控的单台主机回空列表。
  - `create_node_invite {name, labels?}`：回 `NodeInvite`，加入码只出现这一次。管理权限。
  - `rename_node {node_id, name}`、`set_node_labels {node_id, labels}`、`revoke_node {node_id}`：管理权限。
- **事件帧加可选的 `node`**：总控转来的节点事件才有，总控自己的和单台主机的没有。
- **`alert` 帧的 `Alert` 加可选的 `node`**（第 3 步）：总控转来的节点通知才有；`AlertKind` 加 `node_offline`。
- **新帧**：`node_changed {node: NodeInfo, removed}`（节点加入、上下线、改名、改标签、吊销）；`node_resync {node}`（这个节点的事件断了，重新拉它的列表）；`node_status {node, status: HostStatus}`（第 2 步，一个在线节点或总控自己的 CPU、内存、磁盘，约 15 秒一次，不编号、不补发）。
- **类型**：
  - `NodeInfo {id, name, labels, state, is_hub, joined_at_ms, last_seen_ms, version?, hostname?, agents?, status?}`，`state` 是 `online`、`offline`、`incompatible`。`local` 是总控自己，其余是 `node_` 开头的 id。`status` 是最近一次的 `HostStatus`（第 2 步），只有在线的节点和总控自己有。
  - `HostStatus {at_ms, cpu_percent?, cpus?, mem_used_bytes?, mem_total_bytes?, disk_used_bytes?, disk_total_bytes?}`，见第 5 节。
  - `NodeInvite {code, name, labels, expires_ms, command?}`，`command` 在总控配了 `hub.public_url` 时才有。

还不认 `node` 的控制台和 App（第 1 步时的网页控制台、第 4 步之前的 App）连到有节点的总控时，会把节点的事件当成总控自己的。网页控制台第 2 步起分开，App 第 4 步起分开。

## 5. 节点状态

- 第 1 步：在线、离线、版本不兼容，最后在线时间，以及 `node_hello` 报的程序版本、主机名、员工数。
- 第 2 步：CPU、内存、磁盘（`crates/ip-server/src/host_status.rs`）。节点 `welcome` 后马上、之后每 15 秒发一次 `status` 帧；总控自己也每 15 秒取一次样。总控把节点报的时间换成自己的，去掉对不上的数（用的比总共的多、CPU 超过 100），比 1 秒还密的丢掉，推 `node_status` 给控制台，`list_nodes` 里带最近一次的值；节点离线后不再带。
  - CPU：两次取样之间忙的比例（`/proc/stat` 第一行，空闲算 idle 加 iowait），0 到 100，所有核合在一起；节点启动时先取一次样垫底，连上后第一次报的就有。`cpus` 是进程能用的核数。
  - 内存：`/proc/meminfo` 的 `MemTotal` 减 `MemAvailable`。
  - 磁盘：数据目录（`data_dir`）所在文件系统，`statvfs`，已用的算法和 `df` 一样（总块数减空闲块数）。
  - Windows 用 `GetSystemTimes` 的内核时间（已含空闲时间）加用户时间算总量，多处理器组时不把单组数据当成整机 CPU。物理内存用 `GlobalMemoryStatusEx`，磁盘用 `GetDiskFreeSpaceExW` 返回的当前用户可用空间与对应总量。macOS 上 CPU 和内存没有值，磁盘照样有。
  - 第 1 步的总控不认 `status` 帧，忽略并记一条警告，不断开，所以协议版本不用加一。
- 只有当前值，不存历史。

## 6. 请求发到哪里

这一版的原则是“活在员工所在的节点上干”，人选节点，不自动分配。

- 在某个节点上建员工、建岗位：选好节点，发原来的 `create_agent`、`create_role`，带上 `node`。
- 发消息不带 `agent_id` 时，交给所选节点自己的路由规则分派。
- 定时任务在建它的节点上跑，和总控连没连着无关。
- 不同节点上的 id 可能重复（比如都用示例配置），控制台和 App 里一律用“节点 + id”区分。
- 附件传到哪个节点就存在哪个节点，读的时候也要带同一个 `node`。

## 7. 控制台和 App 的变化（第 2 到 4 步）

第 1 步只改协议，控制台界面没动。

第 2 步（`rust/web/src/app.js`、`client.js`，已做）：

- 顶栏加节点切换：`list_nodes` 回的不止总控自己时才有。离线、版本不兼容的节点在选项里写明；地址里的节点不在列表里时也列出来，写“没有这个节点”。
- 地址带上节点：总控自己是 `#/<页>`，别的节点是 `#/n/<节点 id>/<页>`。换节点就是换地址：请求外层带上 `node`，事件只收这个节点的（`client.js` 按事件帧的 `node` 过滤），这个节点上的列表整个重新拉；刷新页面还在这个节点上。这个节点的 `node_resync` 当作 `lagged` 处理。
- 新的“节点”页（`#/nodes`，总控自己的页，地址里不带节点，去这一页不换节点）：每个节点的名字、标签、状态（离线的写最后在线时间）、主机名和版本、员工数、CPU、内存、磁盘（60 秒没更新的变灰）；点名字换到那个节点。管理权限还能生成加入码（只显示一次，配了 `hub.public_url` 时是整条命令）、改名、改标签、吊销。听 `node_changed`、`node_status` 更新。
- 新建员工时先选节点：网页控制台没有新建员工的界面（在 App 里），挪到第 4 步和 App 的节点切换一起做。

第 3 步（已做）：

- 节点页加“全部节点”一览（有别的节点时才有）：每个节点等审批的卡片数、没做完的任务、其中卡住的、今天花的钱（各岗位加语义分派），最后一行合计。用 `client.requestAll` 发三个 `node: "*"` 请求（`list_approvals pending_only`、`list_tasks open_only`、`spend_today`）。第一次打开节点页时拉一次，之后点“刷新”才重拉，不跟着事件变。没回成功的节点那一行是横线，名字后面写原因。点节点名去那个节点的审批页。
- 通知：总控转来的节点通知标题带 `【节点名】`；点开（页面弹的、Service Worker 弹的都一样）先换到那个节点，再打开对话，没有对话的去那个节点的待办；Service Worker 新开窗口时地址是 `#/n/<节点>/chat/<对话>`。节点离线的通知点开去节点页。

第 4 步（Flutter App，`apps/flutter/`，已做）：

- 协议层（`protocol/client.dart`、`models.dart`）：`IpClient.node`（null 是总控自己）：请求外层带上它；事件帧按 `node` 过滤，只交出正在看的节点的，序号照常记所有节点的（补发要接得上）；`node_changed`、`node_status` 从 `nodeFrames` 交出；正在看的节点的 `node_resync` 当 `lagged`。`Alert` 带 `node`。新请求 `listNodes()`，旧主机没有就当单台主机。
- `AppState`：`nodes`、`node`、`switchNode()`（清空这个节点的状态、整个重拉，节点列表留着）；听节点帧更新列表（`node_changed` 不带状态时留着上一次的）。
- 界面：设置“通用”的“主机”一组多一行“节点”（`ui/shell/node_picker.dart` 的下拉框，离线、版本不兼容写明），新建 Bot 的对话框里多一行“建在节点”。都只在有别的节点时才有。Bot 建在选中的节点上（请求带 `node`）。
- 通知：系统通知的 payload 是“节点 id + 换行 + 对话 id”（`alertPayload`），点开先换到那个节点再打开对话。锁屏推送（`push/`）的 payload 还只有对话 id，点开不换节点；节点离线的通知点开去待办。
- 记住节点、天穹上的节点胶囊（issue #229 第 1、2 条）：换过的节点存在本机（`ui.node:<主机地址>`，`AppState.prefs`，不进 `HostEntry`），重开 App 拉到节点列表后、拉员工之前换回去；节点不在了就留在总控、忘掉它，左下胶囊写一句“上次看的节点 … 不在了”。有别的节点时，天穹左下“已连接”胶囊改写“节点 · <名字>”，点上的颜色是节点状态（在线绿、离线灰、版本不兼容橙），点它弹节点列表直接换；单台主机照旧。
- 没做：App 里没有“节点”页和“全部节点”一览（在网页控制台看，#229 第 3 条），也没有生成加入码、吊销这些管理操作。

## 8. 安全

| 风险 | 怎么挡 |
| --- | --- |
| 节点令牌泄露 | 只在节点的密钥文件里，总控只存 SHA-256；在节点页吊销，连接立即断开 |
| 加入码被截获或猜中 | 约 122 位随机、10 分钟、只能用一次；猜错 10 次作废全部待用的 |
| 令牌明文传输 | `node.hub_url` 只接受 https，本机和 `*.ts.net`（Tailscale）可以用 http |
| 别的网页借浏览器连 `/node` | 带 `Origin` 的请求一律拒绝 |
| 日常设备越权操作节点 | 总控转发前按设备的权限检查（`daily_allows`），请求带上设备名和权限；节点再检查一次 |
| 总控被攻破 | 节点按“设备权限和 `node.max_scope` 里低的那个”处理。`max_scope` 默认 `admin`；设成 `daily` 后，改岗位、记忆、路由规则只能在节点本机做 |
| 节点被攻破 | 冒充不了别的节点：总控按连接是谁给事件打 `node`。不能往总控发请求，只能回总控发给它的 `call_id` |
| 某个节点发帧太多太大 | 单帧最大 16 MiB；事件平均每秒最多 1000 条、一下子最多 5000 条，超了断开这个节点 |

节点被攻破时，它自己的员工、数据和密钥都在它手里，这一点和单台主机一样。

## 9. 配置、命令和部署

### 9.1 配置

总控：

```yaml
hub:
  enabled: true          # 省略也算打开
  name: 总控              # 节点和控制台看到的名字，最多 40 个字
  public_url: https://hub.example.com   # 拼加入命令用；不写时加入命令里的地址要人自己填
  call_timeout_secs: 30  # 1 到 600；上传附件固定 120
```

节点（`ip node join` 写）：

```yaml
node:
  hub_url: https://hub.example.com   # 只接受 https，本机和 *.ts.net 可用 http
  token_env: IP_NODE_TOKEN           # 令牌在哪个环境变量里
  max_scope: admin                   # 或 daily
```

一台主机不能同时写 `hub` 和 `node`（不做级联），启动时检查。节点的 `token_env` 算启动必须的环境变量。

### 9.2 命令

| 命令 | 在哪台上跑 | 做什么 |
| --- | --- | --- |
| `ip node invite --config <ip.yaml> --name <名字> [--label <标签>]…` | 总控 | 生成加入码，配了 `hub.public_url` 时打印整条加入命令 |
| `ip node list --config <ip.yaml>` | 总控 | 列出节点 |
| `ip node join <总控地址> <加入码> --config <ip.yaml> [--secrets <文件>] [--token-env <变量名>]` | 节点 | 换节点令牌，在 `ip.yaml` 里加 `node:` 一段，令牌写进密钥文件，没给时打印一次 |
| `ip node leave --config <ip.yaml> [--secrets <文件>] [--token-env <变量名>]` | 节点 | 去掉 `node:` 一段和密钥文件里的令牌。总控上还要在“节点”页吊销，令牌才作废 |
| `ip check` | 节点 | 多一项“总控”：用 `/node/check` 确认令牌有效、总控连得上 |

### 9.3 部署

- **总控**：在 `ip.yaml` 里加 `hub:` 一段，重启。确认反向代理把 `/node`（WebSocket）、`/node/join`、`/node/check` 转过来。
- **Docker 部署的节点**：`docker compose exec ip ip node join <总控地址> <加入码> --config /srv/ip/ip.yaml`，不带 `--secrets`。容器里的 `ip.yaml` 是只读挂进来的，`.env` 也不在容器里，所以命令把令牌那一行和要加的 `node:` 一段都打印出来：令牌那一行由人写进宿主机的 `rust/.env`（`IP_NODE_TOKEN=ipn_…`），`node:` 一段加到宿主机的 `rust/ip.yaml` 末尾，再 `docker compose up -d`。
- **本机运行环境的节点**（[local-runtime.md](local-runtime.md)）：
  ```sh
  ip local exec ip -- node join <总控地址> <加入码> --config ~/.ip/ip.yaml --secrets ~/.ip/secrets.env
  ip local service restart
  ```
  节点只往外连，控制台照旧只监听 `127.0.0.1`。
- **代理**：`ip node join` 和 `ip check` 走 `HTTPS_PROXY`，但节点连 `/node` 的 WebSocket 这一版不走代理，节点要能直连总控。

## 10. 分步

每一步一个 PR。

| 步 | 内容 | 状态 |
| --- | --- | --- |
| 1 | 注册和转发：`hub:`、`node:` 配置，加入码和节点令牌，`/node` 协议，`/ws` 的 `node` 字段和节点管理请求，`ip node`，`ip check` 一项，`ip bench hub` | 做完，只在一台机器上用假模型测过 |
| 2 | 节点状态（心跳带 CPU、内存、磁盘，`node_status`）和控制台界面（顶栏切换、“节点”页、`#/n/<节点>/...`）。“新建员工时选节点”网页控制台没有对应界面，挪到第 4 步 | 做完，只在一台机器上测过（一个总控、一个节点，两个 `ip serve` 进程，假模型 key） |
| 3 | 汇总和通知：`node: "*"`、“全部节点”总览、通知标题带节点名、推送只从总控发、节点离线通知 | 做完，只在一台机器上用假节点、假模型测过 |
| 4 | 部署文档（`deploy-docker.md` 的“多台主机接同一个控制台”）、Flutter App 的节点切换、新建 Bot 时选节点 | 做完，App 只用假主机测过，部署步骤没在真实主机上走过 |
| 5 | 至少两台真的云 Linux 主机、真实模型的验收 | 等人 |

## 11. 不做和以后做

- 跨节点自动分配（按负载、标签挑节点）。
- 跨节点派活（节点 A 上的组长给节点 B 上的员工派活）。
- 把员工从一个节点搬到另一个节点。
- 多个节点共用一个团队上下文（TCMS）。
- 节点指标的历史、Prometheus。
- 总控高可用、多个总控、级联。
- 从总控远程安装、升级节点。
- 从总控进节点的终端、看节点的日志。
- 换节点令牌。

## 12. 定下的问题

维护者说“按 plan 执行”，下面几条照 Claude 的建议定了，维护者可以改：

| 编号 | 问题 | 定的 |
| --- | --- | --- |
| Q-1 | 总控单独一个进程（`ip hub`）还是 `ip serve` 里的开关 | `ip serve` 里的开关，总控自己也是一个节点（`local`） |
| Q-2 | `node.max_scope` 默认哪档 | `admin`；担心总控被攻破的设成 `daily` |
| Q-3 | 团队上下文（TCMS）各节点一份还是共用 | 这一版各节点一份，共用以后单独做 |
| Q-4 | 节点还留不留自己的控制台 | 留，只监听 `127.0.0.1` |

另外，这一版不自动挑节点（第 6 节）。

## 13. 测过什么

第 1 步只在一台机器上测过，模型都是假的：

- 总控（`hub/tests.rs`）：加入码只能用一次、过期、猜错 10 次作废全部；库里只存哈希；改名、改标签、吊销（连接用 4401 断开）；带 `Origin` 的 `/node`、`/node/join`、`/node/check` 回 403；用假节点（tokio-tungstenite）走一遍转发、事件换序号打 `node`、重连补发和 `lagged`；协议版本不同用 4426 关掉但留在列表里；超时和断线时挂着的请求报错；不先发 `node_hello` 的连接被关掉；事件速率桶。
- 节点（`node_link/tests.rs`）：连假总控、发 `node_hello`、跑转来的请求、推事件；`max_scope: daily` 压住管理权限的请求；断线重连并从 `resume_from` 补发；令牌无效或被吊销时不狂连。
- 命令（`ip-cli` 的 `node.rs`）：加、去 `node:` 一段，写、删密钥文件里的令牌（0600、原子替换），已加入或本身是总控时拒绝再加入；`ip check` 的“总控”一项对着假总控测过。
- `ip bench hub`：在一个进程里起一个总控和一个节点（各一个 PostgreSQL 临时 schema、20 位员工），控制台和节点都走本机回环上的真 WebSocket。开发机上 `list_agents` 发给总控自己中位数约 0.06 毫秒，经总控转给节点约 0.09 毫秒，多出约 0.03 毫秒（上限 5 毫秒）；节点一口气发 4000 个事件，控制台 10 到 60 毫秒收齐。接入 CI。
- 没在多台真实主机上跑过，也没用真实模型跑过；跨机房的网络往返不在上面的数字里。真实验收是第 5 步。

第 2 步的节点状态也只在一台机器上测过：

- `host_status.rs`：`/proc/stat` 两次取样算 CPU 比例、计数倒退时没有值；`/proc/meminfo` 算已用内存；数据目录不存在时往上找存在的那一级量磁盘；对不上的数去掉、时间换成总控的。
- 总控（`hub/tests.rs`）：假节点报的状态推给控制台（`node_status`），用的比总共的多的那对去掉；一秒内再报的丢掉；格式不对的忽略、连接照常；`list_nodes` 里带最近一次的值，总控自己的在 `local` 上；节点离线后不再带。
- 节点（`node_link/tests.rs`）：连上假总控、收到 `welcome` 后马上报一次，之后按间隔再报；磁盘有值，Linux 上内存有值。
- 控制台：在本机起一个总控（`hub:`）和一个节点（`ip node invite`、`ip node join --secrets`，两个 `ip serve` 进程、同一个 PostgreSQL 的两个 schema，模型 key 是假的，没发消息），用无头 Chromium 走了一遍：节点页显示两边的 CPU、内存、磁盘；吊销一个从没连上过的节点；生成加入码显示整条命令；顶栏换到节点后地址变成 `#/n/<节点>/roles`、岗位页是节点上的员工，导航链接都带节点，去节点页不换节点，刷新后还在节点上，换回总控地址回到 `#/roles`；窄屏（390 宽）节点页按卡片排。页面没有报错。

第 3 步也只在一台机器上测过，模型都是假的：

- 总控（`hub/tests.rs`）：假节点发的通知到了总控的通知里，标题带 `【节点名】`、标签带节点前缀、打上 `node`，`dismiss` 也改了标签；一口气发 40 条只转 30 条左右（限速）。节点断开后（测试里把 60 秒改成很短）发“节点离线”通知，连回来撤掉。`node: "*"` 的 `list_agents` 回总控和节点各一份，离线的节点那份 `ok: false`；不允许的请求报错。
- 节点（`node_link/tests.rs`）：连上假总控后，自己发的通知和撤销都变成 `alert`、`dismiss` 帧发过去。
- `ip bench hub` 加了 `node: "*"` 的 `list_agents`（总控和一个节点各 20 位员工）：开发机上中位数约 0.64 毫秒，比只问总控自己多约 0.41 毫秒（上限 5 毫秒）。
- 控制台：照第 2 步的办法在本机起一个总控和一个节点（假模型 key），用无头 Chromium 走了一遍：在两边建了几个任务、节点上一个标成卡住，节点页的“全部节点”一览按节点分开数对、合计对；点节点名去 `#/n/<节点>/approvals`；停掉节点进程后点“刷新”，那一行是横线、写“不在线”；60 秒后控制台收到 `node_offline` 的 `alert` 帧，节点重新起来后收到 `dismiss`。页面没有报错。点通知后的跳转（`openAlert`、`sw.js`）只过了类型检查，没点过真的系统通知；Web Push 没对着真浏览器的推送服务试过。

第 4 步：

- App（`apps/flutter/test/nodes_test.dart`，假主机）：单台主机、旧主机不带 `node`、没有节点切换；换到节点后请求都带 `node`，员工列表换成节点的，换回总控不再带；事件只收正在看的节点的；`node_changed`、`node_status` 更新列表，`node_changed` 不带状态时留着上一次的，吊销的去掉；正在看的节点 `node_resync` 时重拉，别的节点的不管；点节点转来的通知先换节点；设置“通用”里的下拉框能换节点；通知 payload 拆得回来。`flutter analyze --fatal-infos` 和整套 `flutter test` 本地过（Flutter 3.47.9，和 CI 同一版）。
- 部署文档：照第 1 到 3 步的行为和 nginx 官方文档写，没在多台真实主机上走过。
