# 外部引擎命令审批验收（2026-12-30）

[#214](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/214) 的两种引擎均用真实账号跑过批准、拒绝和超时。基线为 `afe0f6b`，验证范围为配置了命令审批规则的岗位。使用本地独立的 `ip serve`、PostgreSQL 19 测试库和空工作目录。通过控制台 WebSocket API 发起任务，检查审批卡上的命令，再由测试客户端选择批准、拒绝或不回答。没有在生产服务上运行。

## 实测结果

| 引擎与规则 | 批准一次 | 拒绝 | 不回答 |
| --- | --- | --- | --- |
| Codex CLI 0.180.0，`codex.shell(touch*)` | 等待时文件不存在，批准后出现本轮指定的空文件 | 本轮文件未创建 | 自动拒绝，未创建文件 |
| Antigravity CLI 1.6.6，`antigravity.execute(Write-Output*)` | 工具输出包含本轮两个随机整数的正确乘积 | 工具未返回乘积 | 自动拒绝，未返回乘积 |

每轮使用独立的文件名或算式，结束后无遗留待审批卡。两端的 `timeout_secs` 均为 10。修正卡片和超时原因的时长显示后再次验证，从卡片创建到自动拒绝，Codex 为 10.024 秒，Antigravity 为 10.029 秒。Codex 这次复测续接了之前批准过的对话，仍需重新审批。以上耗时取自审批记录，不含模型响应时间。

## Codex 订阅

- WSL2 Linux x86_64。使用 `ip subscription login codex --role <岗位ID> --config ip.yaml` 登录独立审批目录，通过同一岗位的 `status` 确认是 ChatGPT 登录。使用完整的官方 CLI 软件包，包括配套的命令执行组件。此机的 DNS 配置指向 WSL 挂载目录，测试配置用 `sandbox.engine_read_paths` 只读放行解析器文件，保留外层沙箱。
- 修复前，命令规则判定为 `prompt`，订阅线程实际返回 `approvalsReviewer: "auto_review"`。测试空文件被创建，I.P. 没收到审批请求。仅指定 `granular.rules` 无法保证由用户作决定。
- 修复后，开会话和续接都请求 `approvalsReviewer: "user"`。发任务前检查服务返回的审批人和命令规则开关。若为自动审核、字段缺失或规则未启用，停止本轮，不发送 `turn/start`。配置命令审批的 API key 岗位也使用此检查。未配置命令审批的岗位仍走原路径。

## Antigravity

- Windows x86_64。官方 `agy acp --sandbox` 使用已登录的 Google 账号。验收机的 CLI 依赖 Windows 用户目录，临时启动器补齐本机用户和系统目录变量，关闭默认自定义项，原样传递 ACP 标准输入输出。启动器不读取凭据、不代答审批，也未加入产品。测试用 Windows 开发配置，未启用 I.P. 内置 shell。
- 真实执行请求把命令放在 `rawInput.CommandLine`。按该格式复现时，旧实现漏掉了命令前缀规则。现在仅对 `execute` 补齐审批用的 `command`，保留原有 `command`、`cmd` 的优先级和原始工具记录。
- 另测写文件时，批准后命令仍被 CLI 自身的沙箱拒绝。保留该限制，用只读算式区分命令实际执行与被拒绝。批准只回答本次权限请求，不改变沙箱权限。

## 回归与边界

- `ip-engines`、`ip-runtime`、`ip-server` 和 `ip-cli` 分别在 PostgreSQL 和 SQLite 上运行测试。每轮 544 项通过，默认跳过的两项 Codex CLI 测试另行运行通过。这两项自动化测试使用本地模拟模型接口，与上面的真实账号验收分开。
- 未测试真实 API key 计费路径、Antigravity 会话续接、Linux 上的 Google 登录、Claude Code 或各端图形界面。未改动桌面版引擎范围。长期授权、重启后恢复待审批命令仍不支持。
