# intelligent-position（I.P.）

中文 · [English](README.en.md)

一套开源的“AI 原生组织架构”：把公司里的岗位做成由数字员工承担的单元，人只在关键节点拍板。
运行底座是一个 Rust 进程，跑在一台云 Linux 主机上，每个数字员工是进程里的一个异步任务。装了内核和团队上下文系统的电脑也是一个运行环境：一条命令装在自己的电脑上，后台运行，见[《本机运行环境》](docs/ip/local-runtime.md)。

> 项目还在开发中，没有正式发布。下面“现在到哪一步”写的是真实状态：哪些用真实模型跑通过，哪些只用假服务测过。

## 这是什么

- **协调和执行分两层。** 协调员用云端最强的模型，只负责接需求、派活、汇总；执行员工用便宜的模型取数、写报告、干活。执行层以后换成岗位专家小模型，只需换一个端点。
- **路由先给方案，人来改。** 一条需求先按人写的规则分派，规则没命中再请模型判断，拿不准就发一张决策卡片给人选。人改派过的决定生成规则草案，人批准后才生效。
- **员工是任务，不是进程。** 空闲的数字员工只占几十 KB 以内的内存，一台 4 核主机上常驻几百个。性能算功能的一部分，启动、内存、并发都有基准。
- **权限集中在一个配置文件。** 岗位、员工、模型、数据源、MCP 服务器、预算都写在 `ip.yaml` 里。shell 命令跑在 bubblewrap 沙箱里，默认断网；密钥只放环境变量。
- **宏观研报岗位做主要展示。** 宏观研报岗位：取宏观数据，写带来源和观测日期的研究报告。第二个岗位运维测试已上线，在维护者自己的模型中转站上值班。另有九个岗位（文档写作、数据整理、初中数学、SEO、法律助理、公司法务、财务、模型后训练、AI Infra）各用真实模型在虚构材料上跑通过一次完整链路。

## 现在到哪一步

| 部分 | 状态 |
| --- | --- |
| 宏观研报岗位：协调员派活 → 研究员取数写报告 → 交回 → 汇总 | 用真实模型和真实数据跑通过一次（2026-11-11，美国数据），见[验收记录](docs/ip/acceptance-2026-11-11.md) |
| 质量评测 `ip eval` | 两个固定问题的冒烟测试用真实模型跑过多遍，能发现明显退步。比较模型用 16 题的评测集：2026-11-30 第一次比较，程序判分研究员用 `gpt-6-luna` 10/16、`gpt-6-astra` 9/16（[记录](docs/ip/evals/2026-11-30-macro-models/README.md)）；2026-12-01 改完判分后各重跑一遍，跑的时候的判分是 luna 13/16、astra 11/16，没通过的 8 题逐题看过，全是判分的毛病，判分照这批报告再改五处后对同一批报告重判（没有再调模型），两个都是 16/16。astra 每题约贵 110 倍，研究员继续用 luna；每个模型只跑了一遍（[记录](docs/ip/evals/2026-12-01-macro-rerun/README.md)）。所有记录在 [`docs/ip/evals/`](docs/ip/evals/) |
| 中国数据（国家统计局） | 2026-11-15 在境内网络上真实跑通：macro-mcp 的统计局工具能搜指标、浏览目录、取数。2026-11-21 经 Render 上的托管版从境外也真实取到数（[记录](docs/ip/acceptance-2026-11-21-hosted-nbs.md)）；境外主机本机启动开源版没测 |
| 沙箱断网 | 有自动测试（装了 bubblewrap 的机器上才跑）；真实验收的主机没装 bubblewrap，这一项没验 |
| Slack 渠道 | 在真实工作区的公开频道里走通过一次（2026-11-16），见[验收记录](docs/ip/acceptance-2026-11-16-slack.md)。当时经本机转发器连接，回复里没有真实数据；私有频道和私信没验 |
| 运维测试岗位 | 已上线（维护者 2026-12-02 定）：2026-11-24 起在维护者自己的模型中转站主机上每天巡检、查上游新模型、写日报，每周查新版本，每月核模型价格，2026-12-01 只读核对过（[验收记录](docs/ip/acceptance-2026-12-01-ops.md)）；冒烟评测 3 题用 `gpt-6-luna` 通过（[记录](docs/ip/evals/2026-12-01-ops-smoke/README.md)）。员工发的卡片还没人回过，模型端点过载时定时任务不重试 |
| 另外九个执行岗位：文档写作、数据整理、初中数学、SEO、法律助理、公司法务、财务、模型后训练、AI Infra | 每个岗位都有冒烟评测题，用真实模型跑过；完整链路（协调员派活 → 员工做完 → 交回 → 汇总）各跑通过一次：文档写作 2026-12-03 用 `gpt-6-luna`（[记录](docs/ip/acceptance-2026-12-03-doc.md)），其余八个 2026-12-14 用 `glm-5.4`（[记录](docs/ip/acceptance-2026-12-14-roles.md)；四个第一次没交回，改了步数上限和断线重发后重跑通过，法律助理开着沙箱第三次通过）。材料都是虚构的，真实团队材料、Slack、App 没验 |
| Codex 引擎（运维测试岗位用） | 用真实 Codex 跑通过一次示例项目 `examples/ops-demo`（2026-11-14），见[验收记录](docs/ip/acceptance-2026-11-14-codex.md)。消息是从控制台发的，没经 Slack；还没在真实项目上跑过 |
| 员工记忆、上下文机制 | 七步都已做，默认开（2026-11-16 起，`memory: { enabled: false }` 可以关）；2026-11-15 用真实模型把整条流程跑了一遍，2026-11-24 补验了员工照记忆摘要做（`gpt-6-luna` 3 遍，只测了一条规矩，[记录](docs/ip/evals/2026-11-24-memory-follow/README.md)）：人写的决策者笔记和岗位记忆摘要会放进系统提示词；后台会从结束的对话里提炼摘要，再按岗位合并成记忆摘要放进提示词；员工可以用工具查本岗位以前的对话记录，人说“记住”“忘掉”时会记成更正；控制台有“记忆”页，人可以看、改、清空，也可以按对话关掉记忆 |
| 岗位专家小模型 | 还没有，只留了端点接口 |

## 架构

```mermaid
flowchart TB
    entry["入口<br/>Web 控制台、Slack 线程、定时任务"]
    card(["决策卡片<br/>人来选，只能选定一次"])

    subgraph ip["一个 Rust 进程（ip serve）"]
        router{"路由<br/>规则 → 语义匹配 → 兜底"}
        coord["协调层：协调员<br/>接需求、派活、汇总"]
        subgraph exec["执行层：每个数字员工是一个异步任务"]
            direction LR
            macro["宏观研究员<br/>取数、写报告"]
            ops["运维测试<br/>复现、修复、验证"]
        end
    end

    models["模型端点<br/>OpenAI Responses<br/>或 OpenAI 兼容接口"]
    tools["沙箱里的 shell 和文件工具<br/>bubblewrap，默认断网"]
    data["MCP 服务器和数据源<br/>Finance Macro Data API、CSV 目录"]
    codex["外部引擎 Codex<br/>经 /mcp 回调组织工具"]
    store[("PostgreSQL<br/>只追加的事件日志")]

    entry --> router
    router -- "命中规则" --> exec
    router -- "没命中" --> coord
    router -. "拿不准" .-> card
    coord -. "ask_human" .-> card
    coord -- "create_task 派活" --> exec
    exec -- "update_task 交回" --> coord
    coord --> models
    exec --> models
    exec --> tools
    macro --> data
    ops -. "可选" .-> codex
    exec --> store
```

所有写入先记一条事件，再更新查询用的表；Slack 投递器直接从事件日志读，所以重启后不丢也不重发。
代码在 [`rust/`](rust/) 下，13 个 crate，各自的职责见 [`rust/README.md`](rust/README.md)。

## 跑起来

需要 Linux、Rust 1.85 以上、Node.js 18.17 以上（宏观研究员的取数工具 `macro-mcp/` 用 Node 跑）、PostgreSQL 14 以上（不用装扩展），以及 bubblewrap（员工的 shell 命令跑在它的沙箱里）。想用 Docker 一次起齐服务和数据库，见[《Docker 部署》](docs/ip/deploy-docker.md)；装在自己的电脑上（含 macOS，没在真 Mac 上跑过）、开机自启，见[《本机运行环境》](docs/ip/local-runtime.md)。第一次编译在 4 核主机上约 5 分钟，之后服务启动只要几毫秒。

```bash
git clone https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release.git
```

```bash
cd Intelligent-Position-release/rust && cargo build --release --locked
```

```bash
cp ip.example.yaml ip.yaml
```

准备数据库。已有 PostgreSQL 的，把 `IP_DATABASE_URL` 设成你自己的连接串就行；没有的话，下面起一个只给本机用的（开发示例，密码不要用在生产上；本机 5432 被占用时，端口映射和连接串一起改）：

```bash
docker run -d --name ip-pg -e POSTGRES_PASSWORD=ip -p 127.0.0.1:5432:5432 postgres:17
```

```bash
export IP_DATABASE_URL='postgres://postgres:ip@127.0.0.1:5432/postgres'
```

等数据库起来（几秒）再往下走。第一次连接时会自己建 schema `ip` 和表。长期使用要配持久化卷、单独的账号和备份。

然后按你手头有什么，改 `ip.yaml`：

| 情况 | 怎么改 |
| --- | --- |
| 没装 bubblewrap | 装上：`sudo apt-get install -y bubblewrap`，或者用上面的 Docker 部署（镜像里带）。不要为了省事把 `sandbox.mode` 改成 `none`，见下面的“无隔离模式” |
| 没有 FRED 的 key | 不用改。FRED 数据要你自己的 FRED key（[免费申请](https://fred.stlouisfed.org/docs/api/api_key.html)），有了就 `export FRED_API_KEY=...` 再启动；没有时研究员会写“未取得”，纽约联储、财政部、TIC、Federal Register、SEC、国家统计局的数据照常。WhichAPI 托管服务是可选的另一条路：有 WhichAPI 的 key 时 `export WHICHAPI_API_KEY=...` |
| 不用智谱 GLM | 示例配置默认所有岗位用 `glm/glm-5.4`（2026-12-08 起）。换回 OpenAI：把各岗位的 `model` 改成 `openai/gpt-6-luna`（协调员 `openai/gpt-6-astra`），设 `OPENAI_API_KEY`；换别家：照 `endpoints` 里注释掉的 `deepseek` 写一个 OpenAI 兼容端点，再把 `model` 改成 `<端点>/<模型>` |

密钥只放环境变量：

```bash
export GLM_API_KEY=你的密钥   # 智谱开放平台的 key；换回 OpenAI 时设 OPENAI_API_KEY
```

先自检，再启动：

```bash
./target/release/ip check --config ip.yaml
```

```bash
./target/release/ip serve --config ip.yaml
```

浏览器打开 `http://127.0.0.1:7878/`，在控制台里给“小宏”发一句话，比如“点评一下本月 CPI”。

`ip check` 逐项打印 ✓、!、✗，有 ✗ 时按提示改。它不发消息，也不调模型；但会连上数据库、需要时建表，不是完全不写的检查。
起来以后怎么用（控制台各页、决策卡片、给员工材料、手机和 Slack、改配置），见[《使用指南》](docs/ip/user-guide.md)。
用 Slack、Codex 和真实数据完整走一遍的步骤，见[《M2 真实验收手册》](docs/ip/m2-acceptance.md)。

### 无隔离模式（只用于调试）

`sandbox.mode: none` 让模型生成的 shell 命令以服务账号的权限直接在主机上运行。切换工作目录、清空子进程的环境变量都不算隔离：命令照样能读写这个账号能碰到的文件（项目代码、云凭据、SSH 配置等），也没有每条命令的资源上限。只在一次性的、没有敏感数据的开发环境里用，不要在自己的主力电脑或生产主机上打开。沙箱起不来时 `ip check` 报 ✗，服务不会自动降级到无隔离。

## 路线

先后顺序已经定下，真实跑通之前不加新功能。各平台 App 是例外，和下面几项并行在做。每一项的状态在 [`docs/ip/backlog.md`](docs/ip/backlog.md)，下一次发布还差什么见 [`project-spec.md`](docs/ip/project-spec.md) 的“下一次发布还差什么”。

1. **先验证。** 宏观岗位已用真实模型跑通一次。Codex 也用真实的跑通过一次示例项目。国家统计局的数据 2026-11-15 在境内网络上真实取到过。Slack 在真实工作区里走通过一次（2026-11-16）。还差：工程师照手册从头跑一遍。
2. **质量评测。** 评测集 16 题（`rust/evals/macro.yaml`），2026-11-30 用真实模型比过研究员用 `gpt-6-luna` 和 `gpt-6-astra` 的差别（[记录](docs/ip/evals/2026-11-30-macro-models/README.md)）；2026-12-01 改完判分又各跑一遍，重判两个都是 16/16，研究员继续用 luna（[记录](docs/ip/evals/2026-12-01-macro-rerun/README.md)）。
3. **开源发布准备。** 从一个干净的新仓库公开；Finance Macro Data API 已放进 `macro-mcp/`；CI 已恢复；还差工程师通读代码。
4. **上下文机制和员工记忆。** 设计已写，分 7 步做，都已做；2026-11-15 用真实模型跑过一遍；2026-11-16 维护者定默认开。
5. **第二个岗位“运维、测试”。** 已上线（2026-12-02）：在维护者自己的模型中转站上每天值班，见[验收记录](docs/ip/acceptance-2026-12-01-ops.md)。
6. **专家小模型测试。** 这一版不训练，只把现成的后训练模型换端点接进来，用评测集测一遍。

现在不做：新渠道（飞书、邮件）、更多岗位、小模型训练。各平台 App（Flutter，`apps/flutter/`）在做，见 backlog F。

## 文档

| 文档 | 内容 |
| --- | --- |
| [`docs/ip/user-guide.md`](docs/ip/user-guide.md) | 使用指南：装起来、和数字员工对话、处理卡片和任务、接手机和 Slack、改岗位和规则、常见问题 |
| [`docs/ip/project-spec.md`](docs/ip/project-spec.md) | 项目动态规格：已敲定的决定、当前真实状态、先后顺序、开源发布门槛、待定事项 |
| [`docs/ip/backlog.md`](docs/ip/backlog.md) | 还没做完的事，按先后排好，从这里挑活 |
| [`docs/ip/release-checklist.md`](docs/ip/release-checklist.md) | 发布前清单：打包发布前还差什么、谁来做（2026-11-15 核对） |
| [`rust/README.md`](rust/README.md) | harness 的结构、接口、性能实测、各阶段做了什么 |
| [`docs/ip/m2-spec.md`](docs/ip/m2-spec.md) | 渠道、MCP 服务端、外部引擎的接口规格 |
| [`docs/ip/m2-acceptance.md`](docs/ip/m2-acceptance.md) | 真实验收手册 |
| [`macro-mcp/README.md`](macro-mcp/README.md) | Finance Macro Data API 开源版：13 个宏观数据工具（9 个美国、4 个中国国家统计局），MIT |
| [`docs/ip/macro-mcp-open-source.md`](docs/ip/macro-mcp-open-source.md) | Finance Macro Data API 开源前的核对和维护者的决定 |
| [`homepage/`](homepage/) | 项目主页的静态原型 |

## 参与和许可

- 流程和合并规则见 [`rust/CONTRIBUTING.md`](rust/CONTRIBUTING.md)。动到敏感路径的 PR 要有工程师读过代码再合并，其他的本地检查通过后直接合并。
- [`CLAUDE.md`](CLAUDE.md) 是给在这个仓库里工作的 Claude 的规则。
- 代码以 Apache-2.0 发布，见 [LICENSE](LICENSE)；`macro-mcp/` 目录是 MIT，见 [macro-mcp/LICENSE](macro-mcp/LICENSE)。
