# C9 · OpenIP Partner 在云端 Linux 的桌面验收

2026-12-30，关联 [#252](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/252)。**Linux x64 云桌面流程通过**。从下载的 AppImage 打开打包后的客户端窗口，选择本机模式，导入独立数学包，向小算发一道公开题。真实模型回答符合原题要求，完全退出再启动后可在原对话读回。此次按维护者确认的云端环境验收，未覆盖物理 Linux 工作站、独立显卡或实际连接的显示器。

## 构建和环境

- [主分支 a1b6107](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/a1b6107a200d448e249844b2f7e68bcdaf154f70)，手动触发 [desktop-package #22](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52806160374)，桌面版 0.0.1，构建号 22。使用 Actions 测试包，未发布新版本。下载后比对了产物 ZIP 的 SHA-256 和包内校验文件，传到测试机后再验文件。
- Ubuntu 26.04 LTS、x86_64、KVM。另开 Xvfb 显示会话（1320 × 880），用 Xfce 窗口管理器、软件渲染、独立的 D-Bus 会话、GNOME Keyring、HOME 和 XDG 目录。缺少的托盘依赖和测试用 GTK 绑定从系统软件源取出，只放在测试目录。没有安装系统包或接管已有桌面。
- AppImage 放在测试用户目录，赋予执行权限后直接启动。通过窗口输入、文件选择器及截图验收。本次 Partner 的 SQLite 数据通过只读连接核对。运行中内核与同次构建的 x64 `.deb` 内核逐字节一致。本机 WSL2 的准备性检查未计入云端成绩。

| 文件 | SHA-256 |
| --- | --- |
| `OpenIP-Partner-0.0.1-22-linux-x64.AppImage` | `e188f790b967f4048e2f27e63dc77bd2ed0ddbe95d3b0b3f32bcc4eb6d1dd477` |
| `openip-partner_0.0.1-22_amd64.deb` | `34e778d468c2917fc9ee68467752006659e6cf0de9cc2af6152d0d7aa5806391` |
| `math.ipctx` | `a1d0de1c229da70e0ecb89feaed8fea4646d5d671b8e51dfaf8e5a92fe4192b2` |

## 逐步验收

| 操作 | 观察和核对 |
| --- | --- |
| 空目录启动 | 选择“在这台电脑上用”，在引导页选择兼容 OpenAI 的自定义端点。进入导入页时会话、消息、轮次均为 0。 |
| 从文件选择器打开 `math.ipctx` | 预览列出 2 个岗位、2 位员工和 5 条新增上下文。确认前没有组织配置、团队条目或上下文 Markdown。 |
| 点击“导入并重启内核” | 旧内核退出，新进程接管。生成 1 份导入前备份。组织有 2 个岗位、2 位员工，团队索引有 5 条，目录里有 2 份 Markdown。包里不含 `.git`，导入前备份的仓库为 0 次提交，导入后的本地仓库为 1 次提交，均没有远端。 |
| 选择小算，发送一次原题 | 窗口显示“已连接 · 本机”。从小协切到小算，粘贴并核对题目后单击发送。原窗口收到完整回复。转接收到的原始模型回复与保存的员工正文一致。 |
| 关窗后再启动 | 窗口关闭请求后客户端和内核仍在。再次启动 AppImage 唤回原窗口，第二个启动进程退出，原客户端和内核进程保持不变。 |
| 完全退出再启动 | 通过本次会话的托盘菜单接口触发“退出”，两个进程都停止。重新启动后内核进程已更换，选择小算能读回原题和回复。只读核对仍为 1 个对话、2 条消息、1 个成功轮次、5 条团队上下文。再次退出后没有本次客户端或内核残留。 |

## 模型和判分

使用 [math-smoke.yaml](../../rust/evals/math-smoke.yaml) 中的 `tutor-wrong-work`。通过仅监听本机回环的临时转接，把本次岗位的系统指令及单条原题交给服务器已配置的 `gpt-6-luna`。转接只做会话格式转换和一次性限额，不改模型答案。引导页的 `hi` 探测在本地应答。真实上游请求共 1 次，未调用其他题目。此路径没有验证直连供应商的认证或逐字流式输出。

- 小算指出学生的式子展开为 x² + x − 6，原式一次项为 −x。给出 (x − 3)(x + 2) = 0，得到 x = 3 或 x = −2，并代回验证。
- 原题的三组必含词都命中，两条禁用语均未出现。轮次记录为 1 步、5423 毫秒。上游返回输入 1584、输出 194，合计 1778 tokens。未登记模型价格，不据此估算账单。
- 仅验证单题和该构建的客户端链路。未测试其他岗位、额外 MCP 工具、长时间常驻或新用户独立操作。

## 隔离与自动化补充

- 临时转接完成后自动停止，确认端口已关闭。测试前后核对原 ToB 服务和推送中转的进程标识、配置文件摘要及 PostgreSQL 容器启动时间，均未变化。原服务仍在运行。没有改生产配置、迁移业务库或开放公网入口。测试会话结束后清理临时目录和密钥环。
- [x64](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52806160374/job/163455831584) 和 [ARM64](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52806160374/job/163455831489) 的 CI 均通过 Ubuntu 22.04、24.04 和 Debian 13 容器内的 `.deb` 安装、打开、内核检查和卸载保留数据测试。x64 另对照 ToB App 0.8.2 和 Partner AppImage 同时运行。ARM64 未做真实模型桌面验收。
- [Windows 复验](acceptance-2026-12-29-partner-windows.md)单独记录。后续已在 [GitHub 托管的 macOS 桌面](acceptance-2026-12-30-partner-macos.md)完成下载、导包和真实岗位对话。
