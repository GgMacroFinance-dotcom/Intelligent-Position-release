# Security Policy

## Reporting a Vulnerability

**Do not open a public GitHub issue for security vulnerabilities, and do not post exploit details in PRs or discussions.**

We accept reports exclusively through GitHub Private Vulnerability Reporting: open the **Security** tab of this repository and click **Report a vulnerability**. Reports are visible only to you and the maintainers. We do not maintain a separate security email address.

Please include:

- Affected component(s) and commit SHA;
- Minimal reproduction steps and relevant config excerpts (**strip all real secrets**);
- Impact assessment: what can be read or executed, and under what preconditions.

We will acknowledge receipt within **7 days**, confirm findings, and share a remediation plan and timeline. Please keep details confidential until a fix is released.

## Supported Versions

OpenIP does not yet have a formal stable release; security fixes are applied to the latest commits on `main`.

## In-Scope Security Issues

Because the harness executes model-driven tools on a host, we treat the following as high-priority security vulnerabilities:

- **Sandbox escape:** A digital worker's tools reading or writing outside its workspace, reaching the network when network isolation is enabled, or accessing the harness's own environment variables.
- **Secret leakage:** Model endpoint, channel, or MCP server credentials appearing in prompts, logs, events, role memory, or environment variables passed to child processes.
- **Auth & authorization bypass:** Accessing `/ws` without a valid token, `/mcp` accepting a non-current-turn token, or a position invoking unauthorized tools, data sources, or another position's memory.
- **Channel access bypass:** Users outside an allowlist triggering worker runs or resolving another person's decision cards.
- **Control-plane prompt injection bypasses:** Untrusted external content (web pages, tool outputs, channel messages) causing a worker to perform unauthorized actions that programmatic guards are designed to block.

## Known Boundaries (By Design)

The following are explicit architectural assumptions rather than vulnerabilities, and should be understood before deployment:

- **Single-tenant trusted team boundary:** One deployment represents one mutually trusting team. Anyone authorized to access the console can view threads, edit routing rules, and inspect or clear role memory.
- **`sandbox.mode: none` provides zero isolation:** Model-generated shell commands run directly under the service account on the host. Use only in throwaway development environments.
- **Role memory is shared within a position:** Information provided by one user in a thread may be distilled into role memory and influence responses to another user for the same position. Memory is enabled by default; disable globally with `memory: { enabled: false }` in `ip.yaml` or restrict with `memory.roles`. Conversations from external channels are excluded from memory by default.
- **Prompt injection defense is defense-in-depth, not absolute:** Programmatic guards mitigate many untrusted-content attacks (see `docs/ip/context-memory-design.md`, Section 5.7), but cannot prevent all model-level manipulation.
- **Localhost-only default binding:** The console and `/ws` bind to loopback by default. To expose them externally, place them behind a TLS-terminating reverse proxy and configure an access token—and never expose `/mcp` publicly.

---

<details>
<summary><b>中文版（安全政策）</b></summary>

### 安全

#### 报告漏洞

**不要为安全问题开公开的 issue，也不要在 PR 或讨论区里贴细节。**

只接受 GitHub 的私下报告：在仓库页面点 Security，再点 Report a vulnerability。报告只有你和维护者看得到。不另设邮箱。

报告里请写：

- 受影响的部分和提交号；
- 怎么复现，最好有最小的配置和步骤（**去掉真实密钥**）；
- 你认为的影响：能读到什么、能执行什么、要什么前提。

我们会在 7 天内确认收到，核实后告诉你打算怎么修、大概什么时候修。修好之前请不要公开细节。

#### 支持哪些版本

项目还没有正式发布的版本，只修 `main` 的最新提交。

#### 哪些算安全问题

harness 让模型在主机上执行工具，所以下面这些我们特别在意：

- 数字员工的工具绕过沙箱：读写工作目录以外的文件，沙箱设了断网却能联网，拿到 harness 自己的环境变量。
- 密钥泄漏：模型端点、渠道、MCP 服务器的密钥出现在提示词、日志、事件、岗位记忆或交给别的进程的环境变量里。
- 鉴权绕过：没有访问令牌能用 `/ws`；`/mcp` 接受了不是本轮的令牌；一个岗位用到了没有授权给它的工具、数据源或别的岗位的记忆。
- 外部渠道：不在准入名单里的人能让员工干活，或者能点别人的审批卡片。
- 外部内容里的指令（网页、工具结果、渠道消息）让员工做了越权的事，而且程序层面本来应该挡住。

#### 已知的边界

这些是现在的设计前提，不算漏洞，但部署前要知道：

- **一个部署就是一个互相信任的团队。** 能连上控制台的人可以看所有对话、改路由规则、改和清空岗位记忆，没有更细的权限。
- **`sandbox.mode: none` 没有任何隔离**，员工的 shell 命令直接在主机上跑。只在开发时用。
- **岗位记忆在同一个岗位内共享。** 一个人在对话里说的话，可能通过记忆影响这个岗位给别人的回答。记忆默认开启，在 `ip.yaml` 里写 `memory: { enabled: false }` 可以关掉，也可以用 `memory.roles` 只对部分岗位开；外部渠道进来的对话默认不进记忆。
- 模型可能被工具结果里夹带的文字误导。程序挡住了一部分（见 `docs/ip/context-memory-design.md` 5.7），挡不住全部。
- 控制台和 `/ws` 默认只监听本机。要对外提供，请自己放在带 TLS 的反向代理后面，并配置访问令牌。

</details>
