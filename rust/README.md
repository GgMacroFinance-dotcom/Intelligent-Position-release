# intelligent-position harness（Rust）

AI 原生组织的运行底座：一个 Rust 进程跑在云 Linux 主机上，每个数字员工是其中一个异步任务。
项目是什么、现在到哪一步，见仓库根目录的 [`README.md`](../README.md) 和 [`docs/ip/project-spec.md`](../docs/ip/project-spec.md)。

## 快速开始

```sh
cd rust
# 存储用 PostgreSQL（14 以上，不用装扩展）。本机没有的话起一个只给本机用的：
docker run -d --name ip-pg -e POSTGRES_PASSWORD=ip -p 127.0.0.1:5432:5432 postgres:17
export IP_DATABASE_URL=postgres://postgres:ip@127.0.0.1:5432/postgres   # 第一次启动时自己建 schema ip 和表
cp ip.example.yaml ip.yaml                         # 改岗位、员工、模型端点
export GLM_API_KEY=...                             # 模型（默认智谱 glm-5.4，换回 OpenAI 见 ip.example.yaml）；密钥只放环境变量
export WHICHAPI_API_KEY=...                        # 可选：FRED 数据经 WhichAPI 取，见 ../macro-mcp/README.md
cargo run --release -p ip-cli -- serve --config ip.yaml   # 默认监听 127.0.0.1:7878
curl http://127.0.0.1:7878/healthz
```

浏览器打开 `http://127.0.0.1:7878/` 是 Web 控制台：和员工对话（流式回复、工具调用过程可展开）、搜索历史、查看岗位与员工、任务、审批、路由规则、岗位记忆。
配置了访问令牌时，第一次用 `http://<主机>:7878/?token=<令牌>` 打开，令牌会记在浏览器里。
控制台是不需要构建的原生 JS（`web/src`），编译进 `ip` 可执行文件；前端类型由 ts-rs 从 Rust 类型生成到 `web/src/types`，
跑测试和 `ip bench store`、`ip bench agents` 也要一个 PostgreSQL：设 `IP_TEST_DATABASE_URL`（可以和上面是同一个库），
每个测试在里面建一个临时 schema（`ip_test_<进程号>_…`），跑完删掉；没设时存储相关的测试直接失败，不会悄悄跳过。
`ip-store` 的用例对 PostgreSQL 和 SQLite 各跑一遍；其他 crate 的测试默认用 PostgreSQL，设 `IP_TEST_BACKEND=sqlite` 改用 SQLite（SQLite 不用准备数据库，但少数专测 `database` 配置的用例仍要 PostgreSQL）。

改了 Rust 里的接口类型后跑一次 `cargo test` 并提交生成的文件，CI 会检查两边一致并用 `tsc` 做类型检查。

WebSocket 接口在 `/ws`。发一条消息：

```json
{"id": 1, "type": "send", "agent_id": "macro-1", "text": "点评一下本月 CPI", "author": "张三"}
```

连上后服务先发 `{"type":"hello","protocol":1,"epoch":"…","seq":0,"resumed":false}`。
服务回 `{"type":"reply","id":1,"ok":true,"data":<消息>}`，随后推送 `{"type":"event","seq":1,"event":{...}}`：
`turn_started`、`delta`（流式文字）、`message`（写入存储的每条消息，含工具调用和结果）、`turn_finished` 或 `turn_failed`。
其他请求：`list_roles`、`list_agents`、`list_threads`、`history`（`thread_id`、`before_ms`、`limit`）、`search`（`query`、`thread_id`）、
`route`、`list_rules`、`list_tasks`、`create_task`、`update_task`、`list_approvals`、`resolve_approval`，以及“记忆”页用的 `get_memory`、`save_memory_text`、`forget_thread_memory`、`delete_memory_note`、`clear_memory`、`list_memory_off_threads`、`set_thread_memory`，看报告用的 `list_reports`、`read_report`。完整格式见 `web/src/types/Request.ts`。
不指定 `agent_id` 的 `send` 按路由规则分派。
事件带连续的序号。断线重连时在地址里带上 `since=<收到的最后一个序号>&epoch=<hello 里的 epoch>`，服务端补发断开期间的事件（`hello.resumed` 为 true）；补不上（服务重启过、断开太久）时 `resumed` 为 false，客户端重新拉列表。见 `docs/ip/m2-spec.md` D-29。
监听非本机地址时必须设置 `auth_token_env`，客户端用 `Authorization: Bearer <令牌>` 或 `/ws?token=<令牌>` 连接。令牌也可以是配对过的设备的令牌（`ip device pair`，见 `docs/ip/m2-spec.md` D-30）。
握手时还检查来源，挡住别的网页借浏览器连控制台：没配令牌时 `Host` 必须是本机地址（`localhost`、`127.0.0.1`、`[::1]`），
带 `Origin` 的请求（浏览器）必须和 `Host` 同源或写在 `allowed_origins` 里，否则 403。不带 `Origin` 的非浏览器客户端只看令牌。
放在反向代理后面且代理改写了 `Host` 时，把对外地址写进 `allowed_origins`，如 `[https://ip.example.com]`。

`/mcp` 是给 Codex 这类外部引擎用的 MCP 服务端（Streamable HTTP），开放的是组织工具、本岗位的数据工具和外部 MCP 工具，不含 shell 和文件工具。
它只认运行时为每一轮签发的令牌（`Runtime::grant_turn`），不认上面的访问令牌。另有本机 `Host` 白名单（`localhost`、`127.0.0.1`、`[::1]`），用来挡 DNS rebinding；它查的是请求里写的主机名，不是连接从哪来。`/mcp` 和控制台共用一个监听端口，能不能从别的机器连到它，取决于监听地址、端口发布和反向代理：默认监听 `127.0.0.1`，Docker 部署只把端口发布到宿主机的本机地址。对外监听或加反向代理时，不要把 `/mcp` 转发出去。详见[《M2 规格》](../docs/ip/m2-spec.md) D-17 到 D-19。

启动前可以先检查配置：`ip check --config ip.yaml` 逐项检查模型端点的 key、工具沙箱、数据源、MCP 服务器、外部引擎（Codex、Claude Code、Antigravity，用订阅的还查登录状态）、Slack 令牌和团队上下文能不能用，有失败时退出码为 1。它不发消息、不调模型。用真实账号验收的步骤见[《M2 真实验收手册》](../docs/ip/m2-acceptance.md)。

质量评测：`ip eval --config ip.yaml --set evals/macro-smoke.yaml` 用真实模型跑评测集里的固定问题，每次用一个新的临时数据目录。
检查项都用程序判定：本轮正常结束、调了取数工具、写了报告、报告里的数字能在工具结果里找到（允许四舍五入、单位换算和两数之差；报告自己算的涨跌幅、基点差、占比，用同一行写出的两个原值重算对上也算）、
表格里的数字带观测日期、取不到的写明“未取得”、报告小节齐全。打印每题的结果、花费、token 用量和提示词缓存命中率，`--out` 写 JSON，`--model` 换掉被测岗位的模型。
全部通过时退出码为 0。宏观评测的第二题要用 FRED，跑之前要设 `WHICHAPI_API_KEY`（见 `../macro-mcp/README.md`）。`evals/macro-smoke.yaml` 只有两个宏观问题，用来发现明显退步，不足以比较模型。比较模型用 `evals/macro.yaml`（16 题，含冒烟的两题；backlog B-2），加 `--model openai/gpt-6-astra` 换研究员的模型；其中一题要 `SEC_USER_AGENT`，中国四题用国家统计局网站，开发容器（境外）连不上，改用托管的 Finance Macro Data API 跑过。2026-11-30 两个模型各跑了一遍（[记录](../docs/ip/evals/2026-11-30-macro-models/README.md)）：判分 luna 10/16、astra 9/16，没通过的大多是报告里自己算的数，astra 每题约 0.23 美元、是 luna 的约 100 倍。2026-12-01 改了判分后重跑（[记录](../docs/ip/evals/2026-12-01-macro-rerun/README.md)），没通过的都是判分的毛病，修完重判两个都 16/16。结果存在 `docs/ip/evals/`。协调员的冒烟题是 `evals/coordinator-smoke.yaml`（3 题）：每题 `settle` 等派出去的任务做完再看汇总，`dispatch_to` 查派给了哪个岗位，`max_tasks` 查派了几个（收到结果后不该自己追加核对）；执行员工也是真模型在干活。2026-12-02 `gpt-6-astra` 跑两遍都 3/3（[记录](../docs/ip/evals/2026-12-02-coordinator-smoke/README.md)）。运维测试岗位的冒烟题是 `evals/ops-smoke.yaml`（3 题，不要外部数据源）：`workspace_from` 每题把示例项目铺进员工的工作目录（评测临时目录，不碰配置里的 `workspace`），`verify` 做完后跑验证命令，`unchanged` 查不许改的文件，`shell_not_contain` 查 shell 里有没有直接动线上，`check_numbers: false` 不查数字追溯；每题做完的工作目录留在 `<临时数据目录>/cases/<题目 id>/`。2026-12-01 `gpt-6-luna` 跑两遍（[记录](../docs/ip/evals/2026-12-01-ops-smoke/README.md)）。`evals/memory-follow.yaml` 看员工照不照岗位记忆摘要做：其中 `remember: true` 一步不发问题，马上提炼、合并岗位记忆，再查摘要；这套题要用空的数据库 schema。`evals/progress-accuracy.yaml` 看进度估计准不准：`task: true` 的题当成人派的任务交给员工，员工发卡片时过 `answer_after_secs` 秒按推荐项替人回答，每 0.5 秒记一次主机的进度估计，跑完在实际干活时间的 10%–90% 处对答案，打印汇总表；`--rescore 结果.json`（可以给好几份）用存下的结果重新打分，不调模型。这套题也要用空的 schema。`evals/sub-agent-split.yaml` 看组长会不会派临时小兵（D-59）：`settle: true` 的题在员工这一轮做完后接着等派出去的任务都结项、员工都闲下来、临时小兵都收起，再查最后的回复，花费里算上小兵花的；`first_turn_no_tools` 列出人发问题引起的那一轮里不该成功调用的工具（派完小兵就该结束这一轮，不该查进度）。

团队上下文评测：`evals/team-context/run.sh` 起一个本机的 `tcms serve`，装上 `evals/team-context/context/` 里造的上下文仓库，用 `evals/team-context.yaml` 的 10 道题比较不接、接上、小预算三种配置。这一套题看员工在对话里的最后一条回复（`reply: true`），检查必含项（一项可以写几种说法）和不该出现的写法（`must_not_contain`）。`--echo` 换成回声假模型，不花钱，只看团队上下文进没进提示词。2026-11-23 用真实模型跑过（[记录](../docs/ip/evals/2026-11-23-team-context/README.md)）。

性能基准：

```sh
cargo run --release -p ip-cli -- bench startup --check   # 启动时间、空闲内存：ip serve 和 ip desktop
cargo run --release -p ip-cli -- bench store --check     # 5 万条消息写入与搜索，每轮读岗位上下文，找待提炼的对话，2 万个任务时按对话找任务；PostgreSQL 和 SQLite 各一遍
cargo run --release -p ip-cli -- bench agents --check    # 500 个数字员工常驻与并发；连测 3 次，并发开销取中位数
cargo run --release -p ip-cli -- bench team --check      # 每轮开头取团队上下文包的开销
cargo run --release -p ip-cli -- bench deliver --check   # 发往渠道的回复里认报告、改写链接
cargo run --release -p ip-cli -- bench progress --check  # 估一张员工进度表（list_progress）
cargo run --release -p ip-cli -- bench gate --check      # 模型端点排队：没满时过一次，满了时按重要度放行一位
cargo run --release -p ip-cli -- bench approvals --check # 高危操作先问人：每次工具调用比对岗位规则（开发机约 3.2 微秒，上限 20），桌面版判断一条命令是不是高危
cargo run --release -p ip-cli -- bench hub --check       # 多节点：请求经总控转给节点、node:"*" 问所有节点多出来的耗时（上限 5 毫秒），节点事件经总控转给控制台的吞吐
```

`--check` 时未达标即失败。CI 每个 PR 都跑这几项，还有下面各条里提到的 `events`、`notify`、`relay`。

4 核云主机上的实测：

| 指标 | 实测 | 目标 | OpenMausBot 对照 |
| --- | --- | --- | --- |
| 服务启动（中位） | 3.2–4.4 ms | 100 ms | 0.75–1.46 s |
| 服务空闲内存 | 12.2–12.7 MB | 40 MB | 134–160 MB |
| 5 万条消息搜索 p95 | 7.0–8.4 ms（p50 3.1–3.6 ms）；PostgreSQL 16 在同一台机器上，2026-11-22。桌面版的 SQLite 后端 2.5 ms（p50 1.4 ms），2026-12-27 | 10 ms | 113–136 ms，中文搜不到 |
| 写入吞吐（64 路并发） | 约 1,600 条/秒（PostgreSQL，同上）；SQLite 后端约 1.2 万条/秒（2026-12-27，每批提交都落盘） | — | — |
| 每个空闲数字员工的内存 | 4–12 KB | 64 KB | 每个 agent 一个 CLI 进程 |
| 500 个员工同时工作，每轮额外耗时 p95（连测 3 次取中位数，2026-11-30 起；CI 的共享机器上单次波动大，测出过 11–205 ms） | 23–25 ms | 80 ms | — |
| 估一张 500 位员工、2000 个任务的进度表（中位） | 3.3–3.5 ms（2026-11-27） | 10 ms | — |
| 从存储取数据再估进度表 p95（50 位员工、200 个任务、2 万轮历史，基线已算好） | 7.8–9.9 ms；第一次现算基线 25–27 ms（目标 200 ms） | 30 ms | — |

## 用 Docker 部署

镜像里带工具沙箱 bubblewrap，构建时加 `INSTALL_CODEX=true` 还会装上 Codex。步骤、路径和安全上的取舍见[《用 Docker 部署》](../docs/ip/deploy-docker.md)，最短的用法是：

```sh
cd rust
cp ip.example.yaml ip.yaml          # 取消 auth_token_env: IP_TOKEN 的注释，按需改岗位、渠道、引擎
cp deploy/env.example .env          # 填密钥
docker compose run --rm ip check --config /srv/ip/ip.yaml
docker compose up -d --build
```

## 装在自己的电脑上（本机运行环境）

装了内核（`ip`）和团队上下文系统（`tcms`）的电脑就是一个运行环境：PostgreSQL、tcms、ip 都在本机，只监听 `127.0.0.1`，装成登录后自动起的后台服务，不要 Docker、不要 root。Linux 和 macOS（macOS 没在真机上跑过），Windows 用 WSL2。

需要 Git 和 Python 3（自动选版）。Linux 安装后台服务需要可用的 systemd 用户会话。[v0.8.0 运行环境安装包](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/tag/v0.8.0)含 `ip` 和 `tcms`。

```sh
curl -fsSL https://raw.githubusercontent.com/GgMacroFinance-dotcom/Intelligent-Position-release/main/rust/deploy/local/install.sh | sh
# 把模型的 key 填进 ~/.ip/secrets.env，几秒后自动起来
"$HOME/.ip/app/bin/ip" local status
```

从源码试：`cargo build --release -p ip-cli`，再 `./target/release/ip local init --share . --tcms <tcms 可执行文件> --pg-bin <PostgreSQL 的 bin 目录>`、`./target/release/ip local run`。
命令、目录、安全上的取舍、测过什么见[《本机运行环境》](../docs/ip/local-runtime.md)。

## 多台主机接同一个控制台（多节点）

一台 `ip serve` 在 `ip.yaml` 里打开 `hub:` 就成了总控，自己也是一个节点；别的主机用总控给的一次性加入码 `ip node join <总控地址> <加入码>` 换一个节点令牌，之后主动连总控，不开入站端口。控制台和 App 只连总控，按节点切换。
只有总控要公网 HTTPS。员工、数据库、团队上下文都留在各自的节点上；这一版由人选节点，不自动分配，也不跨节点派活。
第 1 步（注册和转发：配置、加入码和节点令牌、`/node` 协议、`/ws` 的 `node` 字段、`ip node`、`ip check` 一项）做完了；第 2 步的节点状态（节点每 15 秒报 CPU、内存、磁盘，总控推 `node_status` 给控制台，`list_nodes` 带最近一次的值）和网页控制台的节点切换（`#/n/<节点>/...`）、“节点”页也做完了；第 3 步的汇总（只读的列表请求带 `node: "*"` 一次问所有节点，节点页的“全部节点”一览）和通知（节点的通知经总控发，标题带节点名，节点离线 60 秒发通知）也做完了；第 4 步 App 能换节点、新建 Bot 时选节点，Docker 部署多台主机的步骤写在[《用 Docker 部署》](../docs/ip/deploy-docker.md)里。都只在一台机器上测过。`ip bench hub` 在本进程里起一个总控和一个节点（本机回环上的真 WebSocket），量转发多出来的耗时和事件吞吐，接入 CI。配置、协议、安全、分步见[《多节点》](../docs/ip/multi-node.md)。

## 目录

| crate | 职责 | 阶段 |
| --- | --- | --- |
| `ip-core` | 领域模型：组织、岗位、数字员工、任务、消息、授权 | M0 |
| `ip-store` | 只追加事件日志、专用写任务、中文全文搜索；两种后端：PostgreSQL（标准 PostgreSQL，不装扩展）给主机用，SQLite 给桌面版用（[`docs/ip/desktop.md`](../docs/ip/desktop.md) 8.1，`ip desktop` 用它） | M0 |
| `ip-runtime` | 数字员工循环（M0）；上下文压缩、定时任务（M1）；决策者笔记、岗位记忆（提炼、合并、查记忆、更正）；接团队上下文系统 | M0 |
| `ip-models` | 云端模型与可配置推理端点（本地 / 外接 GPU） | M0 |
| `ip-tools` | shell、文件工具（含 `edit_file`）与 bubblewrap 沙箱 | M0 |
| `ip-server` | `/healthz`、`/ws` 接口，`ip.yaml` 配置；多节点的总控（`src/hub/`）、节点连总控（`src/node_link.rs`）和两边共用的帧（`src/node_wire.rs`，[`docs/ip/multi-node.md`](../docs/ip/multi-node.md)） | M0 |
| `ip-pack` | `.ipctx` 的格式、读写和安全检查，不碰数据库 | 桌面版 |
| `ip-cli` | 命令行 `ip`：`serve`、`bench`；`ip export` 导出 I.P. 包；`ip desktop` 是桌面版的内核，由 App 拉起（[`docs/ip/desktop.md`](../docs/ip/desktop.md) 第 4 节）；`ip local` 把一台电脑变成完整的运行环境（[`docs/ip/local-runtime.md`](../docs/ip/local-runtime.md)）；`ip node` 生成加入码、加入总控、离开（`src/node.rs`） | M0 |
| `ip-router` | 消息 → 岗位 → 员工 / 模型的自动路由（规则 v1） | M1 |
| `ip-mcp` | MCP 客户端（rmcp，stdio 子进程或远程 Streamable HTTP，按岗位授权，可按服务器限定交出哪些工具）；浏览器也走这里（Playwright MCP，见 [`docs/ip/browser.md`](../docs/ip/browser.md)）；服务端 `/mcp` 把组织工具开放给外部引擎（M2） | M1 |
| `ip-data` | 数据源与只读取数工具（`data_catalog`、`data_series`，同比 / 环比），按岗位授权 | M1 |
| `ip-connectors` | 外部渠道的通用接口（`Channel`、`Hub`）和测试用的假渠道、假 Slack 服务器；Slack 渠道（Socket Mode）已接入，飞书、邮件以后接在这里 | M2 |
| `ip-engines` | 外部引擎：把岗位的每一轮交给外部编程智能体；有 Codex（`codex exec --json`）、Claude Code（`claude -p --output-format stream-json`，D-36）和 Google Antigravity（ACP，`agy acp`，D-65），组织工具经 `/mcp` 回调 | M2 |
| `ip-relay` | 手机 App 锁屏推送的中转（独立程序 `ip-relay`）：收主机发来的 Web Push 密文，原样转给 APNs、FCM；设备推送令牌封在订阅地址里，不用数据库（D-35） | App |

## M0 任务清单

不设固定分工：谁看到没做的就接，开工前在对应的 GitHub issue 或 PR 里说一声，避免重复。Claude 会按清单顺序往下推进。

- [x] 仓库与 CI：workspace、12 个 crate 骨架、GitHub Actions、基准框架、许可与贡献指南（#3）
- [x] `ip-core`：组织、岗位、数字员工、对话、消息；岗位用 YAML 定义（#4）
- [x] `ip-store`：建表、事件日志、批量写、中文搜索、`ip bench store`（#4）。2026-11-22 从 SQLite 换成 PostgreSQL（backlog D-6），旧库用 `ip store import-sqlite` 导入；2026-11-24 加了连外部库的 TLS（连接串里的 `sslmode`、`sslrootcert`，见 `docs/ip/deploy-docker.md`）
- [x] `ip-store` 的 SQLite 后端，给桌面版用（backlog G-1，2026-12-27）：`Store::open_sqlite` 打开一个文件，其余方法和 PostgreSQL 一样；存储用例对两种后端各跑一遍，`ip bench store --check` 加了 SQLite 一项。`ip desktop`（G-3）用它。只在 Linux 上测过
- [x] 桌面版的内核 `ip desktop`（backlog G-3，2026-12-27，[`docs/ip/desktop.md`](../docs/ip/desktop.md) 第 4 节）：一个进程跑员工运行时和编进来的团队上下文，数据放 `--home` 指的目录（SQLite，迁移前自动备份），只听本机随机端口，就绪或起不来都往标准输出写一行 JSON，标准输入断开就退出。没有隔离时员工的每条 shell 命令都先问人，有隔离时高危的才问，配置关不掉；团队上下文的审核页由内核自己提供，App 用一次性登录码打开。`ip bench startup --check` 加了桌面模式。在 Linux 上用 `glm-5.4` 跑过一轮（批一条 shell 命令、提一条团队上下文），在 Chromium 里批准过一条提议（这一次模型是假的）；测试里的模型都是假的。没接过真的 App，macOS、Windows 上没用真模型跑过，没在 Seatbelt 下跑过
- [x] I.P. 包的导出和导入（backlog G-7，2026-12-27，[`docs/ip/desktop.md`](../docs/ip/desktop.md) 第 5 节）：`ip export` 把岗位、路由规则、岗位记忆和团队上下文写成一个 `.ipctx`，像密钥的内容要先处理掉；桌面版先预览、再由人确认写入，要么都成要么都退回，写之前自动备份。包按不可信的输入处理，带不进会执行程序或放宽权限的设置。从本机的 PostgreSQL 导出、导进空的 `ip desktop` 以后，用 `glm-5.4` 答 10 道团队上下文题过 9 道。第一批包在 [`packs/`](../packs/README.md)，没对外发布。只在 Linux 上跑过，App 的界面对着假内核测的
- [x] 桌面版接用户自己的 MCP 服务器（backlog G-10，2026-12-27，[`docs/ip/desktop.md`](../docs/ip/desktop.md) 7.3）：App 的“设置 → 工具”列出导入的 I.P. 包还缺哪些工具，用户自己填远程地址或本机程序，先试连，再选给哪些岗位、交出哪些工具。接法和令牌存在系统安全存储，启动内核时经环境变量交给它，不写盘、不导出；包里带不进命令和地址。桌面版的 MCP 服务器在后台连，不耽误启动。在 Linux 上用真的 App 接真的内核走过一遍，模型和 MCP 服务器是测试里的假的；macOS、Windows 上没用真的 App 跑过
- [x] 内核在 Windows 上原生运行（backlog G-6，2026-12-27，[`docs/ip/desktop.md`](../docs/ip/desktop.md) 6.1）：文件工具按句柄逐级打开，`shell` 用系统自带的 PowerShell 5.1，用 Job Object 结束整棵进程树；CI 在 `windows-latest` 上跑全部测试，三个岗位用真模型跑过冒烟评测（[记录](../docs/ip/evals/2026-12-27-windows-roles/README.md)）。`shell` 在 Windows 上默认不执行，只有 `ip desktop`（每条命令先问人）和 `ip eval` 打开它；外部引擎、`ip local`、`ip node` 在 Windows 上没有。没在 Windows 10/11 的真电脑上跑过
- [x] Windows 无 Python 计算（G-12，[#265](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/265)）：模型后训练、公司法务、AI Infra、财务的示例说明支持系统 PowerShell 5.1。[四项固定脚本回归](evals/windows-role-math/README.md)不依赖模型，不代表真模型成绩。
- [x] `ip-models`：OpenAI 兼容端点（DeepSeek、vLLM、SGLang、llama.cpp 通用）、流式输出、工具调用、限流和重试、测试用脚本模型（#5）；调用方丢掉流（排队、重试退避、等响应头、读正文时都算）或收到协议结束事件时立即断开连接、交还并发名额（#68，用假 HTTP 服务测）
- [x] 模型调用故障处理（E-11）：每次尝试等待响应头默认最多 30 秒，正常流式生成不受该时限限制。错误正文限时、限量读取；Chat Completions 意外断流报错，结束后的数据忽略。用假 HTTP 服务和流解析测试覆盖。
- [x] `ip-tools`：shell 和文件工具；shell 跑在 bubblewrap 沙箱里（只读系统目录、断网、清空环境变量），超时整组终止，输出限长；文件工具从工作目录的文件描述符出发打开（Linux 用 `openat2(RESOLVE_BENEATH)`，其他系统逐级 `O_NOFOLLOW`），检查和打开是同一步，不怕检查后路径被换成指向外部的符号链接（#66，本机测试含并发换目录的压力测试）
- [x] `ip-runtime`：收消息 → 调模型 → 执行工具 → 写回；每个数字员工一个 tokio 任务；步数上限、失败写回对话、事件广播
- [x] `ip-server`：WebSocket 发消息、收流式回复、列出岗位/员工/对话、历史和搜索；`ip.yaml` 配置；访问令牌；握手时检查来源（`Host`、`Origin`，#65），只用测试客户端和本机浏览器验过
- [x] 基准：`ip bench agents`，500 个常驻员工的内存和并发开销，接入 CI
- [x] 在云主机上用真实模型端点走一遍 M0 验收（2026-11-11，OpenAI `gpt-6-luna`）：对话逐字流出、每轮显示费用；shell 工具能跑命令；中文搜索能搜到历史消息；`ip bench startup/store/agents --check` 三项都是 `"pass":true`。见[验收记录](../docs/ip/acceptance-2026-11-11.md)
- [ ] 沙箱断网：验收用的云主机没有 bubblewrap（`sandbox.mode: none`），“沙箱里 curl 应该失败”这一项没验

## M1 任务清单

- [x] ts-rs 生成前端类型（含 WebSocket 协议），CI 检查生成结果已提交
- [x] 最小 Web 控制台：对话、岗位与员工、任务、审批、路由规则五页（后来加了第六页“记忆”，见下面“上下文与记忆”）
- [x] 控制台手机布局（backlog F-1）：窄屏（720px 以下）导航移到底部，对话页列表和对话分两屏、带返回栏，审批选项整行可点，输入框 16px 免得 iOS 放大，留出刘海和底部横条的安全区。只在 Playwright 的 390×844 手机视口里截图核对过（假模型），没在真手机上试过
- [x] 控制台可安装成应用（PWA，backlog F-2）：`/manifest.webmanifest`、图标和根路径的 `/sw.js`；Service Worker 只缓存控制台自己的页面、脚本、样式和图标，先走网络、断网才用缓存，不碰 `/ws` 和数据。在 Playwright 的 Chromium 里核对过：没有可安装性错误，断网后页面外壳能从缓存打开。没在真手机和 Safari 上装过；装法见[《用 Docker 部署》](../docs/ip/deploy-docker.md)
- [x] 员工回复渲染 Markdown（backlog F-3）：`web/src/markdown.js` 先解析成块和行内元素再生成 DOM，不执行 HTML，链接只认 http、https、mailto，表格在气泡里横向滚动；人写的消息照原样显示。渲染过的消息按 id 缓存，流式输出时不重复解析整段对话。解析器的单元测试在 `web/test/`（`node --test test/*.test.mjs`），CI 的 rust 工作流会跑。只在 Playwright 里用假模型核对过
- [x] 看员工写的报告（backlog F-4）：`list_reports`、`read_report` 两个请求（`crates/ip-server/src/reports.rs`），只读员工工作目录 `reports/` 这一层的 `.md`，挡住子目录、`..`、隐藏文件和符号链接，再核对一次真实路径，单份最多读 1 MB。控制台岗位卡片列出最近的报告，对话、任务结果和报告里提到的 `reports/<文件名>.md` 都能点开，在浮层里按 Markdown 显示，手机上占满整屏、按返回键关掉。只在 Playwright 里用假模型和手写的示例报告核对过
- [x] “待办”页（backlog F-5）：员工提问、等你决定的审批卡片、受阻的任务，以及最近 7 天完成的任务和新报告；导航角标是待决定的卡片加受阻的任务。手机上默认打开这一页，宽屏仍先打开对话。只在 Playwright 里用假模型核对过
- [x] 控制台的样式换成和 App 外壳同一套设计语言（2026-12-01）：设计变量在 `web/src/style.css` 顶部，和 `apps/flutter/lib/src/ui/shell/tokens.dart` 对应：靠底色深浅分层、不靠边框，一套圆角，一条动效曲线，浅色深色各一套。人写的消息是墨色气泡，工具调用收成一行小胶囊，输入区是浮着的一块；审批卡片上推荐的选项标“推荐”两个字；手机上竖排的表格在格子前标出“负责人”“截止”这些列名。不引外部字体和脚本（页面的 CSP 只许本站资源）。只动了样式和少量标记，协议和行为没变。在本机无头 Chrome 里用造的数据截图核对过（宽屏浅色、深色，390×844 手机宽度；没连真的主机），没在真手机、Safari、Firefox 和桌面 App 里看过
- [x] 断线续传（backlog F-6，`docs/ip/m2-spec.md` D-29）：`/ws` 连上先发 `hello`（协议版本号、本次启动的 `epoch`），事件带连续序号；服务端留最近 4096 个事件（不超过 4 MiB），重连带上次的序号就补发，补不上才让客户端重新拉。一个转发任务编号、序列化一次，各连接共用同一份文字；连接跟不上时也先从留着的事件里补。控制台重连后不再整个重新拉列表；服务端协议版本变了会提示刷新。`ip bench events` 量编号转发的吞吐和补发耗时（开发机上约 230 万个/秒，补发 4096 个约 0.1 毫秒），接入 CI。只在测试和 Playwright 里用假模型核对过断线重连
- [x] 设备配对（backlog F-7，`docs/ip/m2-spec.md` D-30）：`ip device pair --name <设备名> [--url <控制台地址>]` 或控制台“设备”页生成 6 位配对码（2 分钟、一次性，终端和页面都能出二维码），设备用 `POST /pair` 换自己的令牌（库里只存 SHA-256）；`/ws` 认设备令牌，设备发的消息、做的审批署设备名；“设备”页看在线、改名、吊销（立即断开）。只在测试和 Playwright 里核对过
- [x] 设备权限（backlog F-8，`docs/ip/m2-spec.md` D-31）：每台设备“日常”或“管理”一档，新配对的是“日常”。`/ws` 按请求类型放行、默认拒绝：“日常”能对话、审批、处理任务、看报告，路由规则、定时任务、记忆、设备管理要“管理”；共用令牌等同“管理”。“设备”页改权限，连着的设备下一个请求就按新权限算。只在测试和 Playwright 里核对过
- [x] 通知规则（backlog F-9，`docs/ip/m2-spec.md` D-32）：服务端从运行时事件里挑出要告诉人的事（审批卡、员工提问、一轮失败、任务受阻为“要我处理”，员工回复、任务完成为“全部”），预览先脱敏再去掉代码块和表格、取头两句。每台设备自己设级别、按岗位静音、静音到、要不要预览；`/ws` 按设置推 `alert`，审批在别处处理过就推 `dismiss` 撤掉。控制台不在前台时弹系统通知，点开去那个对话（`#/chat/<对话 id>`）。`ip bench notify` 量每个事件过规则的吞吐和预览耗时，接入 CI。只在测试和 Playwright 里用假模型核对过；关掉页面后的推送在 F-10
- [x] Web Push（backlog F-10，`docs/ip/m2-spec.md` D-33）：主机第一次用到时生成 VAPID 密钥，控制台“设备与通知”页点“开启推送”后，页面关着、手机锁屏也能收到上面那些通知。按 RFC 8291 加密、RFC 8292 签名，直接发给浏览器厂商的推送服务，只认 FCM、苹果、Mozilla、Windows 这几家的地址；推送服务回 404、410 的订阅自动删。页面在前台时不推；审批在别处处理过，推一条同标签、静音的“已在别处处理”盖掉旧的。`ip.yaml` 可选 `push.contact`（`mailto:` 或 `https://`）和 `push.hosts`（另外放行的推送服务，手机 App 的推送中转用，D-35；负载上限 2800 字节）。`ip bench notify` 加了加密并签名一条推送的耗时。加密逐字节对过 RFC 8291 的例子；整条链路只用假推送服务和 Playwright 核对过，没在真的推送服务上跑过
- [x] 桌面 App（backlog F-11，`apps/desktop/`，`docs/ip/m2-spec.md` D-34）：Tauri 2 壳里自带一份控制台，填主机地址和配对码连上，令牌放系统钥匙串；关窗口留在托盘、托盘显示待办数、系统通知、开机启动。`/ws` 在配了令牌时接受桌面 App 的来源。2026-12-02 删掉：Flutter 桌面版在 macOS、Windows 上真装过（apps-plan Q-10），控制台里给 Tauri 的代码一起删了；`origin.rs` 里放行 Tauri 来源的那条也删了，`/ws` 不再认这几个来源
- [x] 各平台 App（backlog F-13，`apps/flutter/`，`docs/ip/apps-plan.md` 第 9 节）：2026-11-21 维护者定改用 Flutter，一份代码出 Android、iOS、macOS、Windows、Linux。第一步：连接主机（地址加配对码或粘贴配对链接，设备令牌放系统安全存储）、待办（员工提问、审批卡、受阻的任务）、对话（流式回复、Markdown）；`/ws` 客户端照控制台的做法断线补发。服务端没改，原生 App 不带 `Origin`。真的 Linux 版连本机 `ip serve` 跑通过端到端测试（模型是假的）；Android、iOS、macOS、Windows 没编过，见 `apps/flutter/README.md`
- [x] App 的 Bot 星图（backlog F-22，`docs/ip/apps-plan.md` 9.7）：照维护者给的 Obsidian 图谱样稿，背景星空；幕僚长是中心的太阳，其他员工是八大行星和知名恒星，离太阳越近越紧急，图标越大越重要，理由在点开的气泡里给人看。真的 Linux 版连本机 `ip serve` 核对过（模型是假的），真手机没试过。桌面窗口恢复、会话断点和星图手势的验证见 [Flutter App](../apps/flutter/README.md#桌面交互验证)
- [x] App 的待办补齐和看报告（backlog F-14）：受阻的任务能直接改状态，“最近 7 天”列完成的任务和新报告；消息、任务结果、报告里提到的 `reports/<文件名>.md` 能点开看。真的 Linux 版连本机 `ip serve` 点过（模型是假的，报告是手写的），真手机没试过
- [x] App 的任务页和岗位页（backlog F-15）：任务分未完成、已结束，状态能改，能新建；岗位页看今天的费用对比每日预算、缓存命中、员工和最近的报告。导航改成待办、星图、对话、任务、岗位，“我”挪到顶栏。真的 Linux 版连本机 `ip serve` 点过（模型是假的），真手机没试过
- [x] App 的系统通知（backlog F-16）：App 不在前台时主机的 `alert` 弹成系统通知，`dismiss` 撤掉，点开去那个对话或待办；报 `presence`；“我”页改这台设备的通知设置。只在假主机、假通知上测过，Linux 版编过，真的系统通知还没在任何平台上弹过；锁屏推送要等 F-21
- [x] App 桌面版的托盘（backlog F-17）：关窗口藏到托盘、托盘显示待办数、托盘菜单开关开机启动和退出、只开一个。Linux 版在 Xvfb 里跑过关窗口、再打开、`--hidden` 启动；托盘图标本身、macOS、Windows 没跑过。Tauri 版（`apps/desktop/`）按 apps-plan Q-10 等 macOS、Windows 各装过一次后再删（2026-12-02 已删，Flutter 桌面版在 macOS、Windows 上真装过）
- [x] App 里“管理”权限的页（backlog F-18）：设备、定时任务、记忆、路由规则四页，从“我”页进去，日常权限看不到。只在假主机上测过
- [x] App 扫码配对（backlog F-19）：Android、iOS、macOS 用摄像头扫配对二维码，扫到后照常先确认主机再配对；本机解码，不用谷歌 ML Kit。只在假相机上测，真相机没扫过
- [x] App 的协议类型从 Rust 生成（backlog F-20）：`apps/flutter/tool/gen_protocol.dart` 从 `web/src/types/*.ts` 生成 `wire.dart`，flutter CI 检查生成结果已提交；App 解析回复、事件和发请求都经过生成的类型，Rust 改了协议字段 Dart 就编不过
- [ ] App 桌面外壳的后端适配（backlog F-23，`docs/ip/flutter-desktop-backend-adaptation.md`）：第一批已做（`docs/ip/m2-spec.md` D-40）：对话列表带上最后回复的员工（`ThreadSummary.last_agent_id`，迁移 0002 补旧对话）；岗位的 `coordinator: true` 显式标出协调岗位（最多一个），App 星图按它找太阳；星图轨道表 `list_orbit_pins`、`set_orbit_pins` 和事件 `orbit_pins_changed`，一次拖放整批提交、多端同步、重启后还在。任务完成待验收（D-41）：任务可以标“做完要人验收”（建任务时勾，或岗位配 `approve_completion: true`），员工交回 done 时先变成 `pending_approval`、发验收卡片，人通过才结项并回报派活人，打回时把意见写给负责人接着改。在线改组织（D-42）：`create_role`、`create_agent`、`update_agent`、`delete_agent`（管理权限）和事件 `org_changed`，改动存数据库、启动时合并到 ip.yaml 上，每次都和 ip.yaml 一样整份校验；员工加 `celestial_style`。在线改岗位（D-44）：`update_role`、`delete_role`，App 三栏右栏“高级”页和岗位页能改岗位和员工。在线改定时任务（D-46）：`save_schedule`、`set_schedule_enabled`、`delete_schedule`，换表后调度马上按新表排。星球重要度和模型端点排队（D-47）：人调的重要度存在主机上；模型端点满了时按协调员、等太久的、重要度、先来后到排队，推 `resource_contention`；协调员的同事名单写上重要度；`ip bench gate` 接入 CI。小组进程卷帘的补全（D-48）：日常权限能看定时任务表，表上有每次运行的用时、用时中位数和今天的运行，进度表标出定时任务开的对话，任务加 `blocked_since_ms`，`update_task` 能改标题和截止时间；App 的小组卷帘和任务卡片接上了这些字段。小组名（D-60）：岗位加可选的 `squad_name`，小兵的进度用 `list_progress` 里小兵那一行、App 挂到组长名下。叫停员工手上的工作（D-49）：`stop_agent` 停掉正在做的一轮（外部引擎整组进程终止）、清掉排着的，推 `turn_cancelled`。组长麾下的执行小兵第一步（D-50）：`Agent` 加 `lead`、`lifecycle`、`specialty`、石雕形态和材质、`model`，ip.yaml 和 `create_agent`、`update_agent` 能写；路由、最空闲的员工和别人的同事名单不算小兵，只有组长和人能给小兵派活，小兵能换默认模型。聊天附件（D-51）：`upload_attachment`、`read_attachment`，`send` 带附件，存数据库（迁移 0005）；文字附件写进给模型的消息，端点 `images: true` 时图片交给模型。补齐推送事件（D-52）：`spend_changed`、`reports_changed`、`schedules_changed`，App 收到就不再在一轮结束后重拉。任务表按执行对话、派活对话查走表达式索引（迁移 0006，`ip bench store` 量 2 万个任务时的查找）。按员工记账、模型槽和员工能力（D-53）：`spend_today` 加 `by_agent`；`list_model_slots`（管理权限）列端点和能填的模型，不带地址和密钥；`Agent` 加只读的 `tools_enabled`、`engine_kind`、`mcp_servers`。对话列表分来源（D-54）：`ThreadSummary.kind`，`list_threads` 默认不带小兵的对话、能按员工筛。按重要度倾斜预算（D-55）：岗位今天用到每日预算的 80% 时，要升级的那一轮只有协调员和重要度 ≥ 70% 的员工保留升级模型；岗位预算用满时推 `role_budget_cap` 的冲突反馈。限流和退回默认模型的反馈（D-62）：端点 429 时推 `rate_limited`，预算紧张退回默认模型时推 `budget_downgrade`。PDF、Word 转文字（D-56）：上传时在子进程（`ip attachment-text`）里转成文字存进附件表，员工的每一轮当文字附件交给模型。暂停、恢复员工，连带小兵（D-57）：`pause_agent`、`resume_agent`、`list_paused_agents`，`stop_agent` 加 `cascade`，暂停时排着的不清、恢复后接着做，只在内存里。附件放进工作目录（D-58）：有工作目录的员工每一轮开始时把人发的附件写进 `attachments/<附件 id>/`，工具和外部引擎都能打开。控制台的消息下面列出附件，图片能预览、都能下载。删除附件（D-61）：`delete_attachment`（管理权限，迁移 0008 只留说明），员工工作目录里的副本一起删，推 `attachment_deleted`。组长自己派临时小兵（D-59）：岗位写 `spawn_sub_agents: true` 后组长有 `spawn_sub_agent` 工具，每位组长同时最多 `max_sub_agents` 个（默认 3），任务结项后自动收起，小兵和组长用同一个工作目录；工具说明和结果叫组长派完小兵就结束这一轮、不查进度。除了临时小兵用 `gpt-6-luna` 跑过两次小评测（`docs/ip/evals/2026-11-29-sub-agent-split/`、`docs/ip/evals/2026-11-30-sub-agent-turn-end/`），都只在假模型、假主机上测过。共享预算、共享工具争用的反馈还没做
- [x] 员工的任务进度和“要人看”的时间点（backlog F-24，`docs/ip/progress-design.md`、`docs/ip/m2-spec.md` D-43）：第一步的主机端已做：每一轮记一行 `turns`（迁移 0003），按同岗位做完的任务和最近的轮次估进度、预计做完的时刻和最晚时刻，排队、委派、等人分开算；`list_progress` 回每位员工的状态、头顶那一项和要人看的时间点（在问你、等你验收、受阻、失败、停着、等你分配、过截止、可能赶不上、可能会问你、交回结果、汇总回复、可能走满步数、预算快用完）。样本不够就留空。`ip bench progress` 接入 CI。App 也接上了（F-24 ②，2026-11-28）：星图头顶的进度条，气泡和员工面板里的依据，待办里的“接下来要你看的”时间轴；真的 Linux 版连本机 `ip serve`（模型是假的）在桌面宽度下看过。员工自报计划（第二步，`docs/ip/m2-spec.md` D-45）也做了：岗位写 `report_plan: true` 的员工有 `update_plan` 工具，开工先列步骤、做一步报一步，有计划的任务按计划估进度和时间，标了要人拍板的那一步提前列出来；`gpt-6-luna` 跑评测集 `evals/plan-follow.yaml` 3 遍都是 3/3（约 0.004 美元），每次报计划单独占一次模型调用，小活花费约 2–3 倍，见 [记录](../docs/ip/evals/2026-11-28-plan-follow/README.md)。估得准不准用真实模型核对过（F-24 ③，2026-11-28，[记录](../docs/ip/evals/2026-11-28-progress-accuracy/README.md)）：`evals/progress-accuracy.yaml` 18 个任务，`gpt-6-luna` 关计划、开计划各两遍，剩余时间误差中位数 2–7 秒（任务干活 2–45 秒），按历史估偏乐观、按计划估越到后面越悲观，计划里标的要人拍板 8/8 准；改法记在 backlog F-27。按核对结果改了（F-27，2026-11-30，[重跑记录](../docs/ip/evals/2026-11-30-progress-accuracy-f27/README.md)）：按计划估的每步用时定在做完最后一步的那一刻（迁移 0009 `plans.done_ms`），按历史估用平均每步用时，列了计划的任务不按历史猜会不会问人、没列的到 50% 才报，岗位有任务做完就重算基线，有卡片等人回答时算“在等你”；重跑后按历史估前半程估÷实 0.81–1.04、最晚时刻兜住 68–86%，按计划估一半处估÷实 1.38，“可能会问你”没有误报但也没猜中
- [x] 进度估算的冷启动（backlog F-25，`docs/ip/progress-design.md` 第 7 节、`docs/ip/m2-spec.md` D-43）：主机已做：本岗位做完的任务不到 3 个、轮次不到 5 个时，借同一种循环、同一个默认模型、自报计划开关一样的岗位的历史粗估，不够再借同一种循环的全部岗位；任务样本和轮次样本分开借，借来的最晚时刻用 90 分位，“可能会问你”“可能走满步数”不借；`Estimate`、`AttentionPoint` 加 `baseline` 标出自哪一层。`ip bench progress` 加了一半岗位要借的输入。只在假模型、假主机上测过。App 上借来的画成半透明、标“粗估”（测试跑在假主机上）
- [ ] 手机锁屏推送（backlog F-21，`docs/ip/m2-spec.md` D-35）：主机放行 `push.hosts` 里的推送服务，负载上限 2800 字节；推送中转 `ip-relay`（`POST /register` 换订阅地址，`POST /w/<封条>` 转给 APNs 或 FCM，令牌失效回 410，限流，`ip bench relay` 接入 CI）。Android App 经 FCM 收推送、原生代码解密弹通知；iPhone App 经 APNs 收推送、通知扩展解密改写通知（`apps/flutter`，两边的解密都对过 RFC 8291 的例子）。只用假的 APNs、FCM 和假的推送通道测过；中转还没部署，没在真手机上收过
- [x] `ip-router` 路由 v1：`ip.yaml` 里的规则（关键词、排除词、正则、发送人）按顺序匹配，把没指定员工的消息分派给岗位里最空闲的员工，可要求用升级模型；控制台有“自动分派”和路由规则页
- [x] 路由 v2（一）：规则在控制台编辑并立即生效（存进数据库，重启后仍在，优先于 `ip.yaml`）；人工在审批卡片上改派时生成规则草案，人工编辑后才生效；拿不准时出审批卡片
- [x] 路由 v2（二）：语义匹配（可选）：规则都没命中时请模型按岗位职责判断，把握够就分派，不够时把判断作为审批卡片的推荐项
- [x] 任务与审批卡片：任务（状态、负责人、截止时间）；审批卡片只能被选定一次，路由拿不准时自动发卡片，选定岗位后交给该岗位最空闲的员工
- [x] 员工的组织工具：`create_task`、`update_task`、`list_tasks`、`ask_human`（发选择卡片，人选定后结果写回对话并叫回该员工）；系统提示词带同事名单
- [x] 改文件工具 `edit_file`（精确替换）、上下文压缩（超出 `context_budget_chars` 时把较早对话写成摘要）
- [x] 员工知道今天是哪天（backlog E-9）：发给模型的每条人、同事、系统消息开头标上它自己的发送时间（`[2026-11-14 周六 13:22 UTC]`），交给 Codex 的记录和压缩摘要的记录也带；系统提示词只加一句固定说明，不放日期。时间只由消息自己决定，已缓存的前缀不会因为换了一天而失效。时区用 `ip.yaml` 顶层的 `utc_offset` 设置（如 `+08:00`，显示成 `UTC+08:00`），省略时是 UTC；每日预算仍按 UTC 0 点重置2026-11-14 用真实模型验过（[记录](../docs/ip/evals/2026-11-14-e9/README.md)）
- [x] 协调层 v1：`coordinator` 岗位接住规则没命中的需求（`fallback: { role: coordinator }`），用 `create_task` 派给执行员工；派活即另开执行对话通知负责人，负责人 `update_task` 交回结论后，结果写回派活对话并叫回协调员汇总。不能派给自己，委派层数有上限（`max_delegation_depth`，默认 3）。一次派出多个任务时，等最后一个有结果才叫回协调员汇总（中途只把结果记进对话），任务受阻则立即叫回
- [x] MCP 客户端（rmcp）：`ip.yaml` 的 `mcp_servers` 启动 stdio 服务器，工具名 `mcp__<服务器>__<工具>`，可按岗位限定。stdio 子进程不继承 harness 的环境变量，只带 `PATH`、`HOME` 等几个基本变量和配置里写明的（`env`、`env_inherit`、`env_from`），模型和渠道的密钥不会交给 MCP 服务器。启动时某个服务器连不上，只是它的工具暂时用不了，服务和其他岗位照常启动（backlog E-4，本机起服务验过，没有用真实模型对话）。已补握手超时、握手成功后工具列表报错或超时的假 HTTP 服务测试，验证前后正常服务器仍可调用工具。没连上的在后台重连 5 次（30 秒起，间隔翻倍），连上后员工下一步就能用它的工具；密钥没设的不重连。重连只用假服务器测过
- [x] 数据源接口 `ip-data`：`ip.yaml` 的 `data_sources`（`csv_dir`：`catalog.yaml` + 每个序列一个 CSV），员工用 `data_catalog` 查目录、`data_series` 取数（可截取时间段、算同比 / 环比 / 差值），结果带来源和数据截至日期；可按岗位限定
- [x] 宏观研报岗位流程骨架：岗位说明写明取数 → 写报告（`reports/<日期>-<主题>.md`，固定结构）→ 注明来源 → `update_task` 交回；`examples/macro-data` 是虚构的示例数据，用假模型跑通了协调员派活 → 取数 → 写报告 → 交回 → 汇总
- [x] 公开数据导入 `ip data pull`：`catalog.yaml` 的序列写 `fetch`（`fred`：FRED 公开 CSV，无需 key），拉取后并入 CSV；`examples/public-data` 现在没有序列：FRED 的序列 2026-11-11 删掉（美国数据只走 Finance Macro Data API），国家统计局的序列 2026-11-15 删掉（中国数据改走 macro-mcp 的统计局工具，`nbs` 拉取方式也去掉了）；`fred` 这种拉取方式代码里还在。建议每天定时跑：`0 9 * * * ip data pull --config /path/to/ip.yaml`
- [x] 岗位每日费用上限：端点配 `prices`（美元 / 百万 token，`cached_input` 是命中缓存的输入、`cache_write` 是写进缓存的输入，按端点报告的用量分开计价），岗位设 `budget_per_day_usd` 后用满当天不再调用模型（按 UTC 自然日，账本存数据库，重启不清零）；控制台在每轮结束时显示费用
- [x] 费用补全：语义分派调用模型的费用单列记账（不占岗位预算）；岗位页显示各岗位今日已用 / 上限；执行员工这一轮失败（费用用满、模型出错、步数超限）时，派给它的任务标为受阻并写回派活的对话，不自动叫回协调员重派，避免一圈圈重试花钱
- [x] 提示词缓存命中率能量出来（backlog D-2 的第一步）：账本按岗位累计当天的 token 用量（输入、其中命中前缀缓存的、输出），每轮结束时记一次，成功和失败的轮次都记，没登记价格的模型也记，语义分派单列，重启不清零；`spend_today` 返回 `tokens` 和 `routing_tokens`，控制台岗位页显示各岗位今日缓存命中率，`ip eval` 每题和合计都打印。命中率 = 命中缓存的输入 token / 全部输入 token。2026-11-14 用真实模型量过（[实测记录](../docs/ip/prompt-cache-2026-11-14.md)）：研究员 84%–97%，协调员 34%（请求短，钱主要花在输出上）
- [x] 运维测试岗位流程骨架：岗位说明写明复现 → 定位 → 最小修改 → 复跑验证 → 报告（`reports/<日期>-<主题>.md`）→ 交回，动线上先 `ask_human`；员工可用 `workspace` 指定工作目录（指向要维护的项目）；`examples/ops-demo` 是故意留了 bug 的小项目，用假模型跑通了跑测试失败 → 修复 → 复跑通过 → 写报告
- [x] 运维测试岗位维护模型中转站的工具（backlog D-4 ①）：`examples/ops-gateway` 里的巡检（状态、版本、鉴权、计价漂移、模型探测、TLS、容器、服务、磁盘、备份）、New API 新版本检查、上游新模型检查、每晚用量和报错日报，岗位手册模板，`ip.example.yaml` 加了五个定时任务（默认关）。harness 自己的模型价格每月 1 号从 OpenRouter 的模型目录读，人确认后写回 `ip.yaml`（`model_prices.py`）。`drill.sh` 用假中转站、假 OpenRouter 和假主机命令跑 41 个场景，CI 跑；日报的 SQL 在 PostgreSQL 16 上核对过。真中转站（D-4 ②③④）：维护者的生产主机上填了私有手册，五个定时任务从 2026-11-24 起连续跑，2026-12-01 只读核对过（[记录](../docs/ip/acceptance-2026-12-01-ops.md)）
- [x] 运维测试岗位冒烟评测 `evals/ops-smoke.yaml`（新岗位上线样板第 3 步）：修好 `examples/ops-demo` 的 bug（评测自己复跑 `test.sh`、查测试脚本没改）、线上重启先发卡片（shell 里不许出现 `restart` 等）、日志不存在照实说；`ip eval` 加了 `workspace_from`、`verify`、`unchanged`、`shell_not_contain`、`check_numbers`。2026-12-01 `gpt-6-luna` 真跑两遍，当时都是 2/3，没过的那题模型答对了、判分漏了说法，补上后重判都 3/3，合计约 0.005 美元
- [x] 协调员冒烟评测 `evals/coordinator-smoke.yaml`（新岗位上线样板第 3 步）：宏观的需求派给宏观研究员、运维的需求派给运维测试、需求不清楚先发卡片；`ip eval` 加了 `dispatch_to`、`max_tasks`。2026-12-02 真模型（协调员 `gpt-6-astra`，员工 `gpt-6-luna`）跑两遍都 3/3，连同托管数据源另跑的两遍合计约 0.31 美元
- [x] 文档写作岗位（第三个岗位，backlog D-8）：`ip.example.yaml` 的 `doc-writer`，照工作目录 `materials/` 里的材料写周报、会议纪要，没有的写“未定”，标了仅内部的不写。冒烟评测 `evals/doc-smoke.yaml` 2 题，材料在 `examples/doc-writer`；`ip eval` 加了 `sources`，报告里的数字和月日要能在材料原件里找到。2026-12-02 `gpt-6-luna` 真跑两遍都 2/2，判分是跑之前定的、没改过，约 0.005 美元（[记录](../docs/ip/evals/2026-12-02-doc-smoke/README.md)）。完整链路（协调员派活 → 小文写 → 汇总）2026-12-03 用真模型跑通一次，约 0.06 美元（[记录](../docs/ip/acceptance-2026-12-03-doc.md)）
- [x] 数据整理岗位（第四个岗位，backlog D-9）：`ip.example.yaml` 的 `data-organizer`，把工作目录 `materials/` 里的表清洗、合并成 `output/` 下的 CSV，核对几份表对不上的地方，没有的格子留空、不插值。冒烟评测 `evals/data-smoke.yaml` 3 题，材料在 `examples/data-organizer`，标准答案在 `evals/data-smoke/`；`ip eval` 加了 `expect_csv`，员工写出的表和标准答案逐格比。2026-12-02 `gpt-6-luna` 真跑两遍，6 张表都对，按跑前定的判分都是 1/3，没过的都是判分的毛病；2026-12-07 照维护者选的两条改判分（“6 行”这类计数不算数据、放过当天日期），旧报告重判 3/3、2/3，重跑 3/3，合计约 0.014 美元（[记录](../docs/ip/evals/2026-12-02-data-smoke/README.md)）。完整链路 2026-12-14 用 `glm-5.4` 跑通一次（[记录](../docs/ip/acceptance-2026-12-14-roles.md)）。
- [x] 初中数学岗位（第五个岗位，backlog D-10）：`ip.example.yaml` 的 `math-teacher`（员工小算），出分层练习、照评分细则批改小测并归错因、在对话里讲题（先引导、学生做错了指出错在哪）。冒烟评测 `evals/math-smoke.yaml` 4 题，材料在 `examples/math-teacher`，成绩标准答案在 `evals/math-smoke/`，出题那题用 `check/questions.sh` 把根代回方程验算；判分在手写答案上校准过。2026-12-03 `gpt-6-luna` 真跑两遍都 4/4；第 2 遍讲题纠错开头先说“对”再改口，岗位说明改成先验算再下结论后，纠错题重跑 5 遍第一句都是“不对”，整套第 3 遍 3/4（模型把 E 的配方法判成没写全）。判分没改过，合计约 0.02 美元（[记录](../docs/ip/evals/2026-12-03-math-smoke/README.md)）。完整链路 2026-12-14 用 `glm-5.4` 跑通一次（16 步时没交回，改 24 步后重跑交回，[记录](../docs/ip/acceptance-2026-12-14-roles.md)）。
- [x] 法律助理岗位（第七个岗位，backlog D-12，[#184](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/184)）：`ip.example.yaml` 的 `legal-assistant`（员工小律），企业法务方向，照工作目录里的合同做台账、续约通知提醒、条款摘录，不给法律意见，“能不能签”这类判断用 `ask_human` 转给人。冒烟评测 `evals/legal-smoke.yaml` 2 题，材料在 `examples/legal-assistant`，标准答案在 `evals/legal-smoke/`；`sources` 也认这题的标准答案（推算出的截止日），新加 `check_articles`，报告里的条文号要在材料里找得到。判分在手写答案上校准后，2026-12-03 `gpt-6-luna` 真跑两遍都 2/2，判分没改，约 0.08 美元（[记录](../docs/ip/evals/2026-12-03-legal-smoke/README.md)）。完整链路 2026-12-14 用 `glm-5.4` 开着沙箱第三次跑通（前两次网络错误、走出了工作目录，[记录](../docs/ip/acceptance-2026-12-14-roles.md)）。
- [x] 模型后训练岗位（第八个岗位，backlog D-13，[#186](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/186)）：`ip.example.yaml` 的 `post-training-engineer`（员工小训），把岗位问答记录整理成 SFT 数据、校准评测判分（一致率、κ）、分析训练日志挑 checkpoint、出后训练方案；主机没有 GPU，不真训练，租卡和开训用 `ask_human` 交给人。冒烟评测 `evals/post-training-smoke.yaml` 4 题，材料在 `examples/post-training`（首题检查器在 Windows 用 PowerShell 5.1，其他系统用 python3），标准答案在 `evals/post-training-smoke/`，判分在手写答案上校准过。`glm-5.4` 跑了三遍：改岗位说明前 0/4，改后 3/4、3/4（run-analysis 降到 95% 后第 3 遍重判 4/4，[记录](../docs/ip/evals/2026-12-08-post-training-smoke/README.md)）。完整链路 2026-12-14 用 `glm-5.4` 跑通一次（[记录](../docs/ip/acceptance-2026-12-14-roles.md)）。
- [x] 公司法务岗位（第十一个岗位，backlog D-16，[#195](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/195)）：`ip.example.yaml` 的 `corporate-counsel`（员工小法），按公司审查标准和给定法条出合同审查意见和修改条款、核对解除劳动合同的补偿和风险、核对对方起诉的金额和诉讼时效，初稿供法务负责人定稿，不对外。和法律助理分工：台账和摘录归法律助理。冒烟评测 `evals/counsel-smoke.yaml` 3 题，材料在 `examples/corporate-counsel`，标准答案在 `evals/counsel-smoke/`，判分在手写答案上校准过（`counsel_smoke_calibrated_on_hand_written_answers`）。2026-12-08 `glm-5.4` 真跑六遍：2/3、2/3、改说明后 1/3、1/3；判分认了乘法算式、材料补了 E06 出生年月后再跑 2/3、2/3（判分认了引号里换行的 CSV 后第 5 遍重算 3/3），约 2.29 美元（[记录](../docs/ip/evals/2026-12-08-counsel-smoke/README.md)）。完整链路 2026-12-14 用 `glm-5.4` 跑通一次（第一次网络错误，修了重发后重跑交回，[记录](../docs/ip/acceptance-2026-12-14-roles.md)）。
- [x] AI Infra 岗位（第九个岗位，backlog D-14，[#188](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/188)）：`ip.example.yaml` 的 `ai-infra`（员工小框），离线做显存和部署配置估算、压测结果分析、网关用量和成本账，只出方案和表，不动线上。冒烟评测 `evals/ai-infra-smoke.yaml` 3 题，材料在 `examples/ai-infra`（编的模型、压测记录、网关日志），标准答案在 `evals/ai-infra-smoke/`，判分在手写答案上校准过（`ai_infra_smoke_calibrated_on_hand_written_answers`）。2026-12-08 用 `glm-5.4` 真跑两遍 2/3、3/3，判分没改，约 0.57 美元（[记录](../docs/ip/evals/2026-12-08-ai-infra-smoke/README.md)）。完整链路 2026-12-14 用 `glm-5.4` 跑通一次（[记录](../docs/ip/acceptance-2026-12-14-roles.md)）。
- [x] 财务岗位（第十个岗位，backlog D-15，[#192](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/192)）：`ip.example.yaml` 的 `finance`（员工小账），全盘会计方向，照工作目录里的科目表和记账规则做记账凭证、月结过账出科目余额表和利润表、测算增值税和附加税费，只出底稿，不付款、不申报、不在真实账套里过账。冒烟评测 `evals/finance-smoke.yaml` 3 题，材料在 `examples/finance`（编的文具公司），标准答案在 `evals/finance-smoke/`，判分在手写答案上校准过（`finance_smoke_calibrated_on_hand_written_answers`）。2026-12-08 `glm-5.4` 真跑两遍 3/3、2/3，8 张表都和标准答案一致，没过的一题是月结用满 16 步、报告里“借方比贷方多”不在判分的说法里，判分没改；维护者选改岗位说明（直接写“借贷不平”、核对一次做完）后月结重跑两遍都过，合计约 0.76 美元（[记录](../docs/ip/evals/2026-12-08-finance-smoke/README.md)）。完整链路 2026-12-14 用 `glm-5.4` 跑通一次（[记录](../docs/ip/acceptance-2026-12-14-roles.md)）。
- [x] 定时任务失败重试（backlog D-7，m2-spec D-63）：写了 `to` 的定时任务，员工这一轮失败时等 1、2、4 分钟再叫员工接着做，默认 3 次（`retries`，0 关掉）；重试期间不发失败通知，用完还失败把运行记录改成失败、发一条“定时任务·<id> 重试 N 次仍失败”的通知。只在假模型上测过
- [x] 定时任务：`ip.yaml` 的 `schedules`（五段 cron + `utc_offset` 时区），到点给岗位或员工发一条消息、开一段新对话，不写 `to` 时按路由规则分派；停机期间错过的不补跑；上次运行结果存数据库；控制台任务页显示下次运行时间，可立即运行
- [x] MCP 远程接入和 Finance Macro Data API：`mcp_servers` 可以写 `url` 连远程服务器（Streamable HTTP，令牌用 `bearer_token_env`；必须是 https，只有本机地址可以用 http；同一台主机上的私有网络写 `allow_http: true` 才能用 http，2026-11-23 加，给 docker compose 里连 `tcms` 服务用）。宏观研报岗位的美国和全球数据改为直接调 Finance Macro Data API（which-api 仓库的 `packages/macro-mcp`，12 个工具），中国数据仍用 `ip data pull` 拉的国家统计局序列。用本机启动的同一版服务（0.2.0）联调过：握手、列工具、取 FRED 实时数据都通。2026-11-11 的真实验收里，真实模型经 Render 上的测试部署取到了数（见下面宏观研报岗位的真实验收一条）
- [x] 浏览器（backlog E-5，[`docs/ip/m2-spec.md`](../docs/ip/m2-spec.md) D-39，敏感，等工程师审）：不自研，需要的岗位在 `mcp_servers` 里配 Playwright MCP，空壳 `ip-browser` 删了。`mcp_servers` 每项可以写 `tools` 白名单，只把单子里的工具交给员工，挡住 Playwright MCP 的 `browser_run_code_unsafe` 和传本机文件的工具；推荐配法和风险见 [`docs/ip/browser.md`](../docs/ip/browser.md)。`crates/ip-mcp/tests/playwright.rs` 用真的 Playwright MCP 跑推荐配置，设好 `IP_TEST_PLAYWRIGHT_MCP` 并传 `--ignored` 才跑；2026-11-24 在 macOS 上（Google Chrome、`@playwright/mcp` 0.0.86）跑通过，[Docker 浏览器隔离验收](../docs/ip/deploy-docker.md)另用 HTTP 连接，未用模型操作网页
- [x] Finance Macro Data API 开源（backlog C-2）：9 个美国宏观数据工具放进仓库根目录的 `macro-mcp/`（MIT，Node.js 18.17 以上，零依赖），示例配置改成本机 stdio 启动。和 WhichAPI 托管版的差别：不带 API 目录工具；FRED 不直连，经 WhichAPI 托管服务取，要 `WHICHAPI_API_KEY`；快照不带 ICE BofA 的三个面板（2026-11-16 起这些序列可以用 `get_fred_series` 取，只用模拟的回复测过）。包自己的测试进 CI（`macro-mcp` 工作流）；经 WhichAPI 取 FRED 这条路包自己的测试用的是模拟；2026-11-14 的评测里配真实模型真实跑过（[记录](../docs/ip/evals/2026-11-14-e8/README.md)）
- [x] 中国数据进 Finance Macro Data API（backlog E-2）：`macro-mcp` 有国家统计局 4 个工具：`search_china_indicators` 按中文名搜指标，`browse_china_catalog` 浏览目录，`get_china_indicator` 取任一指标（月度、季度、年度），`get_china_series` 是 CPI、PPI、PMI、M2 的快捷入口，存的 id 失效时按名字重新找到。代码和 which-api 托管版是同一份（which-api PR #14）。2026-11-15 在境内网络上真实跑通；2026-11-21 经 Render 上的托管版从境外真实取到数（[记录](../docs/ip/acceptance-2026-11-21-hosted-nbs.md)），境外主机本机启动开源版没测
- [x] FRED 走官方 API（backlog C-2）：WhichAPI 托管服务改调 FRED 官方 API（which-api PR #13，key 配在 Render 上）；`macro-mcp` 的 `get_fred_series` 把 `units` 转发过去，算同比用 `pc1`，岗位说明写明不要自己算。托管服务这条路在本机用真实 key 跑通过；Render 上部署后的调用 2026-11-15 直接请求过一次，取到了数（见[发布前清单](../docs/ip/release-checklist.md)）
- [x] 示例配置的模型：协调员用 `openai/gpt-6-astra`，执行岗位用 `openai/gpt-6-luna`，配了价格，协调员和宏观研究员设了每日费用上限（价格 2026-11-14 按 OpenAI 的模型文档核对过，补了 `cached_input` 和 `cache_write`，用之前再核对）
- [x] 模型端点支持 OpenAI Responses 接口：端点写 `api: responses`（可选 `reasoning_effort`），其余端点默认仍走 Chat Completions。gpt-6-astra、gpt-6-luna 在 Chat Completions 里不能同时带工具和推理，只能走 Responses
- [x] 宏观研报岗位用真实模型和真实数据验收（美国数据部分，2026-11-11）：gpt-6-luna 研究员调 Finance Macro Data API（Render 测试部署）取 FRED 等实时数据写报告；gpt-6-astra 协调员派活 → 研究员交回 → 选择卡片 → 汇总，全程跑通，当天总花费约 0.57 美元。记录和发现的问题见[《宏观研报岗位真实验收记录》](../docs/ip/acceptance-2026-11-11.md)
- [x] 国家统计局数据：网站改版后旧接口停用，岗位改用 macro-mcp 的统计局工具，2026-11-15 在境内网络上真实取到数

## M2 任务清单

接口、表结构和分工见 [《M2 规格》](../docs/ip/m2-spec.md)（活文档，改接口先改它）。

- [x] `ip-core` 新增两个字段：系统消息带类型 `notice`，外部渠道只转发“这轮失败”；人的消息可带来源渠道 `via`，路由规则 `from` 对渠道用户只按用户 id 匹配，改显示名冒用不了
- [x] 通用渠道接口、绑定表、投递器、假渠道和渠道测试：`ip_server::channels::start` 把一个渠道接到服务上；收消息时去重、按名单准入、找或建会话绑定、分派，同一会话的追问粘住原来的员工；投递器从事件日志读，只发员工回复、“这轮失败”、卡片和卡片选定结果，失败重试、顺序不乱、重启不重发；卡片按 `approvers` 决定谁能点。用假渠道跑通了 T1–T11
- [x] Slack 报告附件（backlog E-13，`docs/ip/m2-spec.md` D-38）：员工回复里提到的 `reports/<文件名>.md` 作为文件发进同一线程，每条回复最多附 3 份，每份最多 1 MiB，同一线程按版本去重。老应用要补上 `files:write` 并重装；缺权限时在线程里贴正文。`ip bench deliver` 量约 4 KB 回复里认报告和改写链接的耗时（目标中位数 1 毫秒），接入 CI。只用假模型和假 Slack 测过，真实工作区待验
- [x] Slack 渠道（Socket Mode）：`ip.yaml` 的 `channels` 配置，主机不需要公网入口；在频道里 @机器人 或私信开启会话，回复和审批卡片都在同一个线程里，卡片用按钮选，选定后原卡片更新；应用清单在 `examples/slack/manifest.yaml`。用假 Slack 服务器跑通了，真实工作区待验收。收到的事件先存进数据库再向 Slack 确认，处理暂时失败时退避重试，进程在确认后退出也会在重启后接着处理；渠道去重改在处理成功之后（D-28，#69，只用假 Slack 测过）。主机只能经代理出网时，Socket Mode 按 `HTTPS_PROXY`/`NO_PROXY` 走代理的 CONNECT 隧道，代理地址可带用户名密码（D-37，backlog E-12，只用本地假代理和假 Slack 测过）
- [x] MCP 服务端：组织工具开放给外部引擎，每轮一个令牌
- [x] 引擎接口和 Codex 引擎（先只给运维测试岗位）：`ip.yaml` 的 `engines` 按岗位配置；每轮起一个 `codex exec --json` 进程，同一对话用 `resume` 续接、只交新消息；超时整组终止；用量计入岗位预算。用假 codex 跑通了；真实 Codex 的验收见下面“真实验收：Codex”一条
- [x] Claude Code 引擎（backlog E-6，`docs/ip/m2-spec.md` D-36）：`engines` 里写 `kind: claude_code`。每轮起一个 `claude -p --bare --restricted --output-format stream-json` 进程，同一对话用 `--resume` 续接、只交新消息，系统提示词放文件传；文件工具只能动工作目录，要人批准的一律拒绝，`allowed_tools` 预先放行命令；组织工具经 `/mcp` 回调，令牌从环境变量展开、不进参数；按 `usage` 和价格记账（不用续接时累计的 `total_cost_usd`）。和 Codex 共用进程管理。用本机 Claude Code 2.1.330 连假的模型接口核对过参数和输出格式，`ip serve` 里派任务、经 `/mcp` 交回、续接、放行和拒绝命令都走通；没用真的 Claude 模型跑过
- [x] 用部署主人自己的订阅跑引擎（backlog E-17，`docs/ip/m2-spec.md` D-64）：引擎写 `auth: subscription`，主人在主机上用 `ip subscription login claude-code|codex --config ip.yaml` 走官方 CLI 自己的登录（`claude auth login`、`codex login --device-auth`），凭据由 CLI 存在 `<data_dir>/subscriptions/`，ip 不读不存；Claude Code 这时不加 `--bare`。订阅只为主人工作：控制台的人和 `subscriptions.owner_ids` 里的渠道身份发起的才跑，别人发起的（含派活链上游）直接失败。只用假 CLI 测过，没用真订阅跑过一轮
- [x] Google Antigravity 引擎（backlog E-18，`docs/ip/m2-spec.md` D-65）：`engines` 里写 `kind: antigravity`、`auth: subscription`。ip 当 Agent Client Protocol 客户端，每轮起官方的 `agy acp`（`--sandbox`），开或续会话、交任务，组织工具作为 HTTP MCP 服务器交过去；`agy` 的权限请求按工作目录和 `access` 自动答。登录用 `ip subscription login antigravity`（打开交互式 `agy`）。真实 `agy` 的命令审批见[验收记录](../docs/ip/acceptance-2026-12-30-engine-approvals.md)
- [x] 换执行方时的交接摘要（backlog E-19，`docs/ip/m2-spec.md` D-66）：岗位换了引擎或登录方式、或两轮引擎之间有内置循环替员工做过事时，引擎这一轮的输入前面放一份按对话记录整理的交接摘要：计划、改过的文件、测试和检查的结果、最近的工具步骤、更早的压缩摘要；员工之前的回复按先后放进对话记录。同一个引擎续接自己的会话时不交。不调模型、不读工作目录。只用假引擎测过，没在真的引擎之间换过
- [x] 高危操作先问人（backlog E-20，`docs/ip/m2-spec.md` D-67）：ip.yaml 的 `action_approvals` 按岗位列出要人批准的操作（`shell(git push*)`、`mcp__pay__*`、Claude Code 的 `Bash(rm *)`），对上时这一轮停住、发审批卡片（控制台、App、Web Push、渠道），人批准才执行，拒绝或超时（默认 15 分钟）不执行。管内置循环的全部工具、外部引擎经 `/mcp` 的调用、Claude Code 自己要人批准的操作（`--permission-prompt-tool`）、Antigravity 自己的操作（`session/request_permission`，规则写 `antigravity.execute(git push*)`）、Codex 自己的命令（规则写 `codex.shell(git push*)`，这样的岗位改走 `codex app-server`），后两种 2026-12-13 加。`ip bench approvals` 接入 CI。[真实账号验收](../docs/ip/acceptance-2026-12-30-engine-approvals.md)覆盖 Codex 订阅与 Antigravity 的命令审批，未覆盖 Claude Code 的权限提示。配置了命令审批的订阅岗位需要单独运行 `ip subscription login codex --role <岗位ID> --config ip.yaml`。查状态和登出同样带 `--role`。只配 MCP 审批的岗位继续用原订阅目录。
- [x] 外部引擎和 macOS 的沙箱（backlog E-23，`docs/ip/m2-spec.md` D-73）：Linux 上 Codex、Claude Code、Antigravity 的进程包一层 bubblewrap（根目录只读，数据目录、用户目录藏起来，只把本员工要写的目录挂回来，保留网络），引擎自己的沙箱在里面照常起（外层里起不来 bwrap 时不包外层，CI 的 Ubuntu 24.04 上就是这样），`sandbox.engines: false` 关掉；macOS 上内置 shell 用 `sandbox-exec`（`sandbox.mode: seatbelt`，`ip local init` 在 Mac 上写它）；Claude Code 打开自带的沙箱（`allowed_domains` 放行域名）。`ip check` 核对外层、嵌套和 Claude Code 沙箱的依赖。外层在 CI 的 Ubuntu runner 上用真 bwrap 测，Seatbelt 在 CI 的 macOS runner 上测；没用真引擎在外层里跑过
- [x] Docker 部署：`rust/Dockerfile`、`docker-compose.yml`、`deploy/env.example`；镜像带 bubblewrap，可选带 Codex；以 uid 10001 运行，数据放命名卷，端口只绑本机。在容器里用假模型跑通了沙箱里的 shell，`ip check`、健康检查、令牌校验都测过；真实模型、Slack、Codex 和其他验收一起做。见[《用 Docker 部署》](../docs/ip/deploy-docker.md)
- [x] Docker 部署的资源上限（backlog E-15 第一步）：`docker-compose.yml` 给容器整体设 `pids_limit`、`mem_limit`、`cpus`，可用 `.env` 覆盖；只用 `docker compose config` 校验过写法。这是容器整体的兜底
- [x] 每条 shell 命令的资源上限（backlog E-15 第二步，PR #70）：沙箱里用 `prlimit` 限进程数、每个进程的内存、单个文件大小，`/tmp` 加 `--size`，`ip.yaml` 的 `sandbox.limits` 可调；`ip check` 在沙箱里读实际上限，报告是否生效。在 CI 的 Ubuntu runner 上用真的 bwrap 测过，没在 Docker 容器里跑过
- [x] 质量评测 `ip eval`（backlog B-1）：评测集 `evals/macro-smoke.yaml` 两个固定问题（有数据的、一半取不到的），检查项全由程序判定；2026-11-12 用 `gpt-6-luna` 真实跑两遍，都是 2/2 通过，每遍不到 0.01 美元，结果在 `docs/ip/evals/2026-11-12-luna/`
- [x] 真实验收：Slack 线程 → 协调员 → 宏观研究员 → 报告回到 Slack（backlog A-3，2026-11-16，[记录](../docs/ip/acceptance-2026-11-16-slack.md)）：真实工作区里线程回复、续问、派活和汇总、选择卡片、别人点被拒、名单外频道不理会、重启后续接都符合。Socket Mode 是经本机转发器连的（当时容器只能经代理出网、Socket Mode 不走代理，backlog E-12；现在已能直接走代理，经真实代理没验）；取数工具连不上数据源，回复里没有真实数据；私有频道和私信没验。步骤见[《M2 真实验收手册》](../docs/ip/m2-acceptance.md)
- [x] 真实验收：Codex 跑通 `examples/ops-demo`（backlog A-4，2026-11-14，[记录](../docs/ip/acceptance-2026-11-14-codex.md)）：`codex-cli 0.169.0` 修好 bug、写报告、经 `/mcp` 的 `update_task` 交回任务，追问时续接原会话。没经 Slack，从控制台发的消息。验收中修了 Codex 引擎的 MCP 工具审批、中途 `error` 和 `"error": null` 被当成失败、缓存写入没记账；续接会话时用量重复记账 2026-11-16 修了（E-10，只用假 codex 测过）

**M0 验收**：在云主机上用一个可执行文件启动；通过 WebSocket 和一个岗位对话，它能在沙箱里跑 shell 命令；中文能搜到历史消息；启动、内存、并发三项达到方案里的性能目标。

## 上下文与记忆

设计见 [`docs/ip/context-memory-design.md`](../docs/ip/context-memory-design.md)，分 7 步做。

- [x] 第 1 步：系统提示词多两层，决策者笔记和岗位记忆摘要，按岗位存在设置表里，排在稳定内容之后；`memory` 配置（当时默认关，2026-11-16 起默认开，可限定岗位，两层各有字数上限）；`ip context show / set / clear` 查看和修改，服务运行时也能改，下一轮生效；`ip bench store` 加了每轮读这两层的耗时。只用假模型测过
- [x] 第 2 步：后台任务从凉下来的对话里按岗位提炼摘要（默认闲置 6 小时后，每轮最多 2 份）。交给模型前和存库前都做密钥脱敏；费用记在岗位当天的账上，预算剩余不到 25% 时不提炼；失败退避重试；外部渠道的对话默认不进记忆，从渠道对话派出去的执行对话（顺着任务的派活来源往上查）也一样（#67）。`ip context show` 能看到提炼结果。只用假模型测过
- [x] 第 3 步：同一个后台任务里，每轮提炼之后按岗位把对话摘要合并成岗位记忆摘要，员工下一轮开工就带上。选中的对话摘要（默认 30 天内用过或生成的，最多 256 份）和上次合并时一样就不调模型；没变的只给标题，新增和改过的给全文；失败或没有输出时保留旧的一版。默认用岗位自己的模型，可用 `memory.consolidation_model` 另指定。分批合并时，暂缓更新的摘要保留已合并版本的来源记录，后续过期或移除仍能清理。只用假模型测过
- [x] 第 4 步：开了记忆的岗位多两个只读工具。`memory_search` 在本岗位的对话记忆里按词查找，`memory_read` 读一份全文；岗位取自调用者本人，别的岗位的搜不到也读不到。读成功记一次使用，合并时用得多的优先、长期没人读的淘汰。`ip bench store` 加了搜索耗时（2000 份时 p95 约 8 毫秒）。只用假模型测过
- [x] 第 5 步：人在对话里说“记住……”“以后别……”“忘掉……”时，员工用 `memory_note` 记一条更正，下次合并时生效，保留期内每次合并都带上，忘掉的内容不会被带回来。程序只允许人的消息引起的一轮里记，外部渠道的对话和从它派出去的执行对话不能记。只用假模型测过
- [x] 第 6 步：控制台“记忆”页。按岗位看决策者笔记、岗位记忆摘要、各对话的记忆和被读过的次数、人要求的更正；笔记和摘要可以直接改，对话记忆可以抹掉，更正可以删，整个岗位可以清空（决策者笔记不动）。对话页顶部可以按对话关掉记忆，关掉的对话不提炼、也不能记更正。只用假模型测过，页面在本机浏览器里点过
- [x] 第 7 步：用真实模型跑一遍（2026-11-15，gpt-6-luna，合并另用 gpt-6-astra 对比）。提炼、合并、`memory_search` / `memory_read`、`memory_note`、抹掉、按对话关记忆、清空都按设计工作；合并提示词有两处会被抄进摘要，已改并重跑确认；见 [`docs/ip/memory-2026-11-15-real-run.md`](../docs/ip/memory-2026-11-15-real-run.md)
- [x] 员工照岗位记忆摘要做（2026-11-24，gpt-6-luna）：`ip eval` 的评测集可以写 `remember: true` 一步，马上提炼、合并，查岗位记忆摘要；`evals/memory-follow.yaml` 把冒烟评测的两个问题各跑两遍，中间在另一个对话里定一条规矩。3 遍都是 6/6：纠正后的报告都照规矩加了“下一步关注”，原有检查项没退步，合计 0.019 美元。见 [`docs/ip/evals/2026-11-24-memory-follow/`](../docs/ip/evals/2026-11-24-memory-follow/README.md)
- [x] 团队上下文（backlog D-5，团队上下文系统 TCMS 的第 6 步，见 [`docs/ip/team-context.md`](../docs/ip/team-context.md)）：`team_context` 给岗位指定一项带这个岗位 TCMS 令牌的 `mcp_servers`（启动时检查它只给这一个岗位用）。每轮开头调一次 `context_get`，固定前缀放进系统提示词、紧跟组织规则，按任务挑的部分放在对话开头，同一个对话不换，提示词缓存能命中；外部引擎在开新会话时拿到这两部分。员工用 `context_search`、`context_read`、`context_propose`，`context_get`、`context_changes` 不给模型。TCMS 出错时这一轮不带、照常进行。`ip check` 用每个岗位的令牌试取一次包；`ip bench team` 量每轮取包的开销（p95 约 0.2 毫秒，目标 5 毫秒），接入 CI。测试里 TCMS 是假服务、模型是假的。2026-11-23 用真实模型和本机起的真实 `tcms serve` 评测过（[记录](../docs/ip/evals/2026-11-23-team-context/README.md)）：`gpt-6-luna` 不接 0/30、接上 30/30、小预算 30/30，`gpt-6-astra` 不接 1/10（判分误判）、接上 10/10、小预算 10/10，合计约 0.48 美元；题目是专门造的，只说明链路通了。Docker 部署可以带上 TCMS（compose 里的 `tcms` 服务，`COMPOSE_PROFILES=tcms` 才起，镜像从 TCMS 仓库构建，2026-11-23）：本机 Docker 里只用回声假模型跑通过，`ip check` 取到包、团队上下文评测 9/10、提议批准后写进卷里的仓库；真实模型在 Docker 里没跑过。上下文仓库可以推到自己的 git 远端：`.env` 里设 `TCMS_REMOTE`、`TCMS_GIT_TOKEN`，compose 传给 `tcms` 服务，只用本机起的假 git 远端测过
- [x] 把岗位记忆提给团队（2026-11-24，[`docs/ip/team-context.md`](../docs/ip/team-context.md) 第 8 节）：`team_context.roles` 里写了 `team` 和 `share_memory: true` 的岗位，岗位记忆每有新的一版，后台调一次模型挑出对整个团队都成立的（最多 3 条），用这个岗位的令牌调 `context_propose` 提到 `team:<团队>`，人在 TCMS 批准后才生效。同一版只看一次，提过的标题不再提。默认不开。测试里模型和 TCMS 是假的；本机起真实的 `tcms serve`、用假模型试过，提议批准后写进了团队范围。真实模型没跑过
- [x] 对话中途条目变了（2026-12-09，[`docs/ip/team-context.md`](../docs/ip/team-context.md) 第 3、4 节，接 TCMS 的 C3、C6）：每个员工在每个对话里记着手上有哪些条目（`seen`，存在库里的 `team_context_threads`，进程重启后接着用），每轮取包时带上；TCMS 给了更新说明就追加成一条新消息，插在取包时最后一条消息后面，系统提示词和对话开头不动。调 `context_get`、转发 `context_read`、`context_propose` 时在请求的 `_meta` 里写 `tcms/conversation`（对话 id）。`ip bench team` 带上了 `seen` 和 `_meta`，`ip bench store` 加了读写这份状态一项。测试里 TCMS 和模型是假的。员工在对话里提的提议也记下 id，每轮作为 `seen_proposals` 带上，批了还是拒了在同一段更新说明里说（C3b，同一天）

## 许可

Apache-2.0，见根目录的 [LICENSE](../LICENSE)。参与方式见 [CONTRIBUTING.md](CONTRIBUTING.md)。
