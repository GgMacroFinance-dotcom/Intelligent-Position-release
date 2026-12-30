<div align="center">

<a href="https://openip.space">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/hero-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/hero-light.webp">
    <img alt="OpenIP — 人会轮岗，岗位永远记得。基于 Rust 与 Flutter 的开源 AI 原生组织运行底座。" src="docs/assets/readme/hero-light.webp" width="100%">
  </picture>
</a>

<br/>

<p>
  <a href="https://openip.space"><img src="https://img.shields.io/badge/官网-openip.space-1F4A84?style=flat-square" alt="官网 openip.space"></a>
  <a href="https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/latest"><img src="https://img.shields.io/github/v/release/GgMacroFinance-dotcom/Intelligent-Position-release?label=App&color=B48234&style=flat-square" alt="最新 App 版本"></a>
  <a href="rust/"><img src="https://img.shields.io/badge/Rust-1.89%2B-1F4A84?style=flat-square&logo=rust&logoColor=white" alt="Rust 1.89+"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-524D46?style=flat-square" alt="Apache-2.0 协议"></a>
</p>

<p>
  <strong><a href="https://openip.space">官网</a></strong> &nbsp;·&nbsp;
  <a href="#快速开始">快速开始</a> &nbsp;·&nbsp;
  <a href="#下载-app">下载 App</a> &nbsp;·&nbsp;
  <a href="#实测岗位">11 个岗位</a> &nbsp;·&nbsp;
  <a href="#系统架构">架构</a> &nbsp;·&nbsp;
  <a href="#路线图">路线</a> &nbsp;·&nbsp;
  <a href="#文档索引">文档</a> &nbsp;·&nbsp;
  <strong><a href="README.md">English</a></strong>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/metrics-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/metrics-light.webp">
  <img alt="Rust 运行底座实测基准：3.2 ms 冷启动、12.5 MB 空闲内存、3.2 微秒审批规则匹配、单数字员工 4-12 KB、11 个实测岗位" src="docs/assets/readme/metrics-light.webp" width="100%">
</picture>

</div>

> [!NOTE]
> **持续开发与诚实披露。** OpenIP（`intelligent-position`）尚处于活跃开发期，暂无稳定公开 API 或托管云服务。下文严格区分“真实模型 + 真实数据跑通”、“虚构材料真实模型跑通”与“本机模拟测试”的边界。

## 为什么做 OpenIP

大多数 Agent 框架回答的是“怎么让一个 Agent 把一件事做完”。**OpenIP 想回答的是另一个问题：一家公司的常驻岗位，能不能交给数字员工来承担，人只在关键节点拍板？**

- **协调与执行分两层。** 协调员（幕僚长）用云端最强的推理模型，只负责接需求、派活、汇总；执行岗位用高性价比模型取数、调工具、写报告。执行层后续切换岗位专家小模型，只需替换一个端点。
- **路由先给方案，人来拍板。** 需求先按人写的规则分派，未命中时再走可选语义匹配；拿不准或触发高危操作（ActionGate）时，立即弹出一张单选决策卡片交给人审批。人改派的结果会沉淀为规则草案，批准后才生效。
- **员工是异步任务，不是操作系统进程。** 每个空闲数字员工在单一 `ip serve` Rust 进程中仅占 4–12 KB 内存，一台 4 核主机可常驻数百个岗位。冷启动、内存、检索、审批延迟与多节点转发全部接入 CI 基准门禁（`ip bench --check`）。
- **一份声明式配置管住全部权限。** 岗位、数字员工、模型端点、数据源、MCP 服务器与每日费用上限全部集中在 `ip.yaml`。Shell 工具默认运行在断网的 `bubblewrap` 沙箱中，密钥只走环境变量。
- **只追加事件日志 + 七步岗位记忆。** 所有写入先落只追加事件表再更新查询视图，重启不丢消息也不重发。结束的对话会自动提炼合并进岗位记忆，人会轮岗，岗位永远记得。
- **每个岗位自带评测集（`ip eval`）。** 用固定题集与程序判分验收，换模型、改提示词前后可直接量化对比。

## 界面一览

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-cosmos.webp" alt="桌面 App 星图首页：幕僚长居中为太阳，各岗位数字员工沿轨道运行，左上角是待办卡片" width="100%">
      <br/><sub><b>桌面端星图首页</b> — 幕僚长太阳、三环岗位星轨、实时进度轨与待办浮卡</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-workspace.webp" alt="桌面 App 岗位工作窗：左侧常驻小兵与对话列表，右侧实时巡检结果与 ActionGate 三级审批卡片" width="100%">
      <br/><sub><b>岗位工作窗</b> — 麾下常驻/临时小兵、实测巡检回传与 ActionGate 高危审批卡</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-mobile.webp" alt="iOS 与 Android 原生手机端：竖屏 -52 度对角 3D 三环与横屏桌面比例微缩星图" width="100%">
      <br/><sub><b>手机端双空间形态（iOS &amp; Android）</b> — 竖屏 <code>-52°</code> 对角 3D 三环 &amp; 横屏微缩桌面</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-console.webp" alt="内置多节点 Web 控制台：总控与多台出站 WSS 主机的在线状态、CPU、内存、磁盘与今日花费" width="100%">
      <br/><sub><b>内置多节点 Web 控制台</b> — 总控与多台主机组网、资源监控与每日花费汇总</sub>
    </td>
  </tr>
</table>

<sub>以上截图均来自真实 Metal GPU 编译的 Flutter 客户端与内置 Web 控制台（连接本机仿真数据源拍摄）。</sub>

## 实测岗位

每个岗位都配有岗位说明与冒烟评测题，下面按真实进度披露 11 个岗位的当前状态：

| 岗位 | 职责范围 | 真实状态 |
| --- | --- | --- |
| **协调员（幕僚长）** | 接需求、拆任务、派活汇总、拿不准时发卡片问人 | 与下方全部岗位一起用真实模型跑通过完整链路 |
| **宏观研报** | 经 `macro-mcp` 拉取中美宏观数据，产出带来源与观测日期的研报 | 真实模型 + 真实数据跑通（[验收记录](docs/ip/acceptance-2026-11-11.md)）；配 16 题评测集 |
| **运维测试** | 每日巡检、上游新模型核查、版本与计价巡检、自动出日报 | **已上线值班**，运行在维护者自有模型中转站上（[验收记录](docs/ip/acceptance-2026-12-01-ops.md)） |
| **其余 9 个岗位**<br/>文档写作 · 数据整理 · 初中数学 · SEO · 法律助理 · 公司法务 · 财务 · 模型后训练 · AI Infra | 范围按数百份真实招聘 JD 拆解，覆盖高频日常执行工作流 | 各用真实模型在**虚构材料**上跑通过一次完整派活 → 执行 → 汇总链路（[记录](docs/ip/acceptance-2026-12-14-roles.md)） |

新增岗位请参照[《新岗位上线样板》](docs/ip/role-playbook.md)：JD 调研 → 岗位章程 → 评测题集 → 真实模型端到端验收。

## 快速开始

### 方式一 · 本机运行环境（免 Docker、免 Root）

直接在本机运行 PostgreSQL、团队上下文（`tcms`）与 `ip serve`，仅监听 `127.0.0.1`（Linux / macOS，Windows 使用 WSL2，详见[《本机运行环境》](docs/ip/local-runtime.md)）：

Linux 请先安装并验证 `bubblewrap`。本机安装器找不到沙箱工具时可能生成 `sandbox.mode: none`。配置模型密钥前请检查 `~/.ip/ip.yaml`，参见[沙箱设置](docs/ip/local-runtime.md#6-安全)。

需要 Git 和 Python 3（自动选版）。Linux 安装后台服务需要可用的 systemd 用户会话。[v0.8.0 运行环境安装包](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/tag/v0.8.0)含 `ip` 和 `tcms`。

**macOS** 请在图形登录会话中使用下面的新版脚本。已有 v0.8.0 安装请按[登录代理修复说明](docs/ip/local-runtime.md#41-一条命令)操作，原标签内的旧脚本不包含区域设置修复。

```bash
curl -fsSL https://raw.githubusercontent.com/GgMacroFinance-dotcom/Intelligent-Position-release/main/rust/deploy/local/install.sh | sh
# 将模型密钥写入 ~/.ip/secrets.env，后台服务几秒后自动拉起
"$HOME/.ip/app/bin/ip" local status
```

### 方式二 · Docker 或 Linux 源码编译

容器部署见[《Docker 部署》](docs/ip/deploy-docker.md)。Linux 源码启动需要 Bash、Git、Rust 1.89+、C/C++ 构建工具、PostgreSQL 14+ 和可用的 `bubblewrap`。示例默认启用宏观取数服务，即使还没提问，`ip check` 也需要能在 `PATH` 中找到 Node.js 18.17+。克隆后在 `rust/` 下运行命令，保留默认隔离设置。编译前先做[沙箱预检](docs/ip/m2-acceptance.md#native-preflight)，再用 `ip check` 确认四项资源上限。

```bash
git clone https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release.git
cd Intelligent-Position-release/rust
cargo build --release --locked
cp -n ip.example.yaml ip.yaml
```

已有 PostgreSQL 时，把 `IP_DATABASE_URL` 设为有权初始化的数据库连接串，跳过下面的容器示例。以下仅供本机临时开发，长期使用请设置独立凭据、持久化存储和备份。若 5432 已占用，请同步修改映射的主机端口和连接串。

```bash
docker run -d --name ip-pg -e POSTGRES_PASSWORD=ip -p 127.0.0.1:5432:5432 postgres:17
export IP_DATABASE_URL='postgres://postgres:ip@127.0.0.1:5432/postgres'
docker exec ip-pg pg_isready -h 127.0.0.1 -U postgres
```

等到输出 `accepting connections` 再继续。数据库正在启动时，重复最后一条命令。示例默认用 GLM，换模型请在 `ip.yaml` 中调整端点和岗位，设置相应的环境变量。`ip check` 可能创建数据库架构和表，不发起模型推理。

```bash
read -rs -p 'GLM_API_KEY: ' GLM_API_KEY && echo
export GLM_API_KEY
./target/release/ip check --config ip.yaml && ./target/release/ip serve --config ip.yaml
```

在另一终端执行 `curl -fsS http://127.0.0.1:7878/healthz`，确认返回 `"status":"ok"`，再打开[本机控制台](http://127.0.0.1:7878/)选“小宏”。按[首份报告验收](docs/ip/m2-acceptance.md#first-report)用美国财政部公开数据验证回复并打开保存的报告。这一步会调用模型，可能产生费用。

<details>
<summary><b>安全与隔离</b></summary>

- 密钥与口令**只能**放在环境变量或平台密钥管理中，严禁写入配置文件、Issue 或 PR。
- `sandbox.mode: none` 会直接以服务账号权限在宿主机执行模型生成的 Shell 命令，且无断网和资源上限隔离。**仅限无敏感数据的一次性开发环境调试**，严禁在主力机或生产主机开启；沙箱不可用时 `ip check` 会报错，服务不会自动降级。
- `/mcp` 要求单轮签发令牌并校验本机 `Host` 白名单，切勿通过公网反向代理暴露 `/mcp`。
- [敏感路径独立复核](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/140)和[独立安装走查](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/127)单独跟踪。更多命令见 [Rust 使用说明](rust/README.md)。中英文快速开始核对基线为 [1503f15](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/1503f15)。

</details>

## 下载 App

桌面与手机原生 App 直连你的主机（或多节点总控），支持星图调度、审批红卡、报告阅读与推送。最新版本见 [Releases](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/latest)：

| 平台 | 安装包 | 说明 |
| --- | --- | --- |
| **macOS** | `.dmg` | 已签名 |
| **Windows** | `Setup-*.exe` | 暂未代码签名（SmartScreen 会提示） |
| **Linux** | `linux-x64.tar.gz` | 预编译归档 |
| **Android** | `.apk` | 正式签名 |
| **iPhone / iPad** | TestFlight | 竖屏 `-52°` 对角 3D 三环 + 横屏微缩桌面双形态 |

源码与各平台验证记录见 [`apps/flutter/README.md`](apps/flutter/README.md)。

## 系统架构

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/arch-zh-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/arch-zh-light.webp">
    <img alt="OpenIP 系统架构图：顶层为多端入口与人类决策卡片，中层为单一 Rust 进程（确定性路由层、协调层幕僚长、11 岗位异步 Tokio 执行层），底层由模型推理端点、3.2 微秒 ActionGate 与 bubblewrap 沙箱、MCP 与外部编程引擎、PostgreSQL 只追加事件日志与七步岗位记忆构成。" src="docs/assets/readme/arch-zh-light.webp" width="100%">
  </picture>
</p>

- **Rust 内核（[`rust/`](rust/)）**：14 个 crate，覆盖领域模型、PostgreSQL 事件存储、Tokio 并发运行时、`bubblewrap` 沙箱、ActionGate 审批、路由、MCP 客户端/服务端、多节点 Hub/Node 中继与锁屏推送中继。
- **内置 Web 控制台（`rust/web/`）**：零构建原生 JS 直接编译进 `ip` 二进制，前后端类型由 `ts-rs` 自动对齐。
- **五端原生 App（[`apps/flutter/`](apps/flutter/)）**：一套代码覆盖 macOS、Windows、Linux、iOS、Android，内置中英文切换与 Metal/Impeller 星图渲染。
- **宏观数据 MCP（[`macro-mcp/`](macro-mcp/)）**：MIT 开源，提供 13 个中美宏观经济数据工具（9 个美国 + 4 个中国国家统计局）。

## 逐项真实状态

宏观研报和运维测试已用真实数据验收，另 9 个岗位分别用虚构材料做过端到端测试。App 开发与模型评测并行，独立安装走查和工程师审阅仍待完成。

**宏观 16 题** · [2026-12-01 实测记录](docs/ip/evals/2026-12-01-macro-rerun/README.md)。每个模型跑完全部 16 题。初判使用 [#143](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/143) 的规则，[#145](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/145) 修正五处判分问题后对相同输出重判，未再次调用模型。

| 模型 | 初判通过 / 未通过 | 重判通过 / 未通过 | 总费用 | 总用时约 |
| --- | --- | --- | --- | --- |
| gpt-6-luna | 13 / 3 | 16 / 0 | 0.034 美元 | 383 秒 |
| gpt-6-astra | 11 / 5 | 16 / 0 | 3.72 美元 | 1112 秒 |

结果只覆盖这组题目，当前默认模型以 [ToB 配置示例](rust/ip.example.yaml) 为准。

<details>
<summary><b>展开查看逐项真实状态记录</b></summary>

| 模块 | 当前真实状态 |
| --- | --- |
| **宏观研报端到端** | 2026-11-11 用真实模型与真实美国数据完整跑通（[验收记录](docs/ip/acceptance-2026-11-11.md)）。 |
| **质量评测 `ip eval`** | 宏观 16 题的两次评分见上表。[11 月 30 日首轮](docs/ip/evals/2026-11-30-macro-models/README.md)另有一次数据服务不可达。 |
| **中国数据（国家统计局）** | 2026-11-15 境内网络实测跑通，2026-11-21 境外经托管版实测取数成功（[记录](docs/ip/acceptance-2026-11-21-hosted-nbs.md)）；境外主机本机直跑开源版未测。 |
| **沙箱断网隔离** | 装有 `bubblewrap` 的主机自动测试全部通过；真实验收云主机当时未装 `bubblewrap`，现场验收待补。 |
| **Slack 渠道** | 2026-11-16 在真实工作区公开频道经本机转发器跑通一次（[记录](docs/ip/acceptance-2026-11-16-slack.md)）；私信与私有频道未验。 |
| **运维测试岗位** | **已上线**：2026-11-24 起在维护者自有模型中转站每日值班巡检，2026-12-01 只读核对通过（[记录](docs/ip/acceptance-2026-12-01-ops.md)），3 题冒烟集 `gpt-6-luna` 全通过（[记录](docs/ip/evals/2026-12-01-ops-smoke/README.md)）。上游过载时定时任务暂未自动重试。 |
| **其余 9 个执行岗位** | 文档写作（2026-12-03，`gpt-6-luna`，[记录](docs/ip/acceptance-2026-12-03-doc.md)）与其余 8 个岗位（2026-12-14，`glm-5.4`，[记录](docs/ip/acceptance-2026-12-14-roles.md)）均在虚构材料上跑通完整链路；真实团队材料与 Slack/App 联动待验。 |
| **外部引擎 Codex** | 2026-11-14 在 `examples/ops-demo` 示例项目经控制台跑通一次（[记录](docs/ip/acceptance-2026-11-14-codex.md)）；尚未在真实生产仓库验证。 |
| **七步岗位记忆** | 默认开启（`memory: { enabled: false }` 可关）；2026-11-15 完整跑通，2026-11-24 实测 3 遍员工遵循岗位记忆规则（[记录](docs/ip/evals/2026-11-24-memory-follow/README.md)）。 |
| **多节点总控与组网** | [两台云 Linux 复验](docs/ip/multi-node.md#133-双云复验)通过 WSS 代理重连、任务恢复和跨机真实模型对话。鉴权及通知仍待独立复核。 |
| **岗位专家小模型** | 端点挂钩已就绪，待接入现成后训练权重并用评测集验证。 |

</details>

## 路线图

[项目规格](docs/ip/project-spec.md)列出下一版还缺的证据。[待办表](docs/ip/backlog.md)追踪每个事项。

- [x] 宏观研报岗位用真实模型、真实数据跑通
- [x] 质量评测 `ip eval` 覆盖全部 11 个岗位（宏观含 16 题评测集）
- [x] 七步岗位记忆与团队上下文（`tcms`）默认开启
- [x] 运维测试岗位在真实中转站上线值班
- [x] 桌面与手机五端原生 App（macOS、Windows、Linux、Android、iOS）
- [ ] 工程师通读敏感路径代码并照手册从零跑通
- [x] [两台云 Linux 完成多节点实测](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/297)
- [ ] 接入岗位专家小模型并在评测集完成量化对比

## 文档索引

| 文档 | 内容 |
| --- | --- |
| [`docs/ip/user-guide.md`](docs/ip/user-guide.md) | 使用指南：安装、对话、卡片审批、手机与 Slack 接入、修改岗位和规则、常见问题 |
| [`docs/ip/project-spec.md`](docs/ip/project-spec.md) | 项目动态规格：已敲定决策、真实进度、开源发布门槛与待定项 |
| [`docs/ip/backlog.md`](docs/ip/backlog.md) | 排好优先级的工程任务清单 |
| [`rust/README.md`](rust/README.md) | 13 个 Crate 架构、WebSocket 协议、性能基准实测与里程碑记录 |
| [`docs/ip/local-runtime.md`](docs/ip/local-runtime.md) | `ip local` 本机完整运行环境说明 |
| [`docs/ip/multi-node.md`](docs/ip/multi-node.md) | 多台主机接入同一总控（Hub / Outbound WSS）规格 |
| [`docs/ip/m2-spec.md`](docs/ip/m2-spec.md) · [`m2-acceptance.md`](docs/ip/m2-acceptance.md) | 渠道、`/mcp` 服务端、外部编程引擎规格与真实验收手册 |
| [`macro-mcp/README.md`](macro-mcp/README.md) | Finance Macro Data API 开源版（9 个美国 + 4 个国家统计局工具，MIT） |

## 参与贡献

欢迎用中文或英文提交 Issue 和 PR：

- 提交前请先读 [`rust/CONTRIBUTING.md`](rust/CONTRIBUTING.md)（流程、敏感路径清单、本地检查命令）。
- 可直接从 [`docs/ip/backlog.md`](docs/ip/backlog.md) 或带 [`backlog` 标签的 Issue](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues?q=is%3Aissue+is%3Aopen+label%3Abacklog) 认领任务。
- 每次提交须使用 `git commit -s` 带上 `Signed-off-by`（DCO 强制校验）。
- 安全漏洞请通过 [`SECURITY.md`](SECURITY.md) 私下报告，切勿公开提交 Issue。

<a href="https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=GgMacroFinance-dotcom/Intelligent-Position-release" alt="贡献者">
</a>

## 开源许可

主仓库采用 Apache-2.0 协议，见 [LICENSE](LICENSE)；[`macro-mcp/`](macro-mcp/) 目录采用 MIT 协议，见 [macro-mcp/LICENSE](macro-mcp/LICENSE)。
