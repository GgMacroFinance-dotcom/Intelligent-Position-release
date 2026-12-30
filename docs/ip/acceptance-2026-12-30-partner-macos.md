# C9 · OpenIP Partner 在 macOS 上的桌面验收

**云端 macOS arm64 桌面验收通过。** 下载测试包后在原生窗口导入独立的数学包，用真实本地模型完成 1 道岗位题，完全退出再打开，问答和上下文保持不变。见[成功运行记录](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52822071881/job/163510071880)。按维护者确认的云端环境记录，未验证用户自有实体 Mac。

关联 [#252](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/252)。核对 [desktop-package #22](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52806160374)，源提交 [a1b6107](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/a1b6107a200d448e249844b2f7e68bcdaf154f70)。随后 [#321](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/321) 仅更新验收文档，至 [5df15e0](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/5df15e028a40753b682d99387952f620a471687a) 的应用、内核、打包工作流和岗位包内容未变。

## 下载与安装

使用同一构建生成的通用 DMG 和独立数学包。下载后比对 Actions 产物的 ZIP 摘要并核对包内的 SHA-256 文件。

| 文件 | SHA-256 |
| --- | --- |
| `OpenIP-Partner-0.0.1-22-macOS.dmg` | `f75b2337f2c8d2e053436260872487f67ef09c0117b00bbb82030971b000c63d` |
| `math.ipctx` | `a1d0de1c229da70e0ecb89feaed8fea4646d5d671b8e51dfaf8e5a92fe4192b2` |

[安装脚本](../../apps/flutter/tool/package/test_macos.sh)检查了应用签名完整性、版本、应用标识、最低版本和两种架构。安装到一次性运行器的“应用程序”目录，打开 15 秒，验证随包内核就绪、健康检查和关闭标准输入后退出。Partner 和 ToB App 0.8.2 同时运行，移除 Partner 后仍能验证 ToB 的签名且进程存活，Partner 的测试数据标记保留。

| 环境 | 安装及共存结果 |
| --- | --- |
| macOS 26，Apple 芯片 | [通过](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52806160374/job/163480682535) |
| macOS 15，Intel | [通过](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52806160374/job/163480682632) |

该 DMG 使用临时签名。上述检查未覆盖 Developer ID 签名、公证、隔离下载提示、系统升级或已有客户工作区的迁移。

## 窗口与模型

使用一次性、带图形会话的 GitHub 托管 Mac，系统为 macOS 26.7.3，arm64。只在此环境用 AppKit、系统事件和 Vision 操作窗口。从启动到退出都使用测试包原有的窗口和系统文件选择器。

- 把 DMG 内应用复制到“应用程序”，核对签名、版本 0.0.1（22）和身份 `online.openip.partner`。直接运行安装后的程序及其自带内核。没有重打包、修改应用或替换内核。
- 初始用户目录没有 Partner 数据。点击“在这台电脑上用”，选择“本机 Ollama”。实际提供本机 OpenAI 兼容接口的是 [llama.cpp b13797](https://github.com/ggml-org/llama.cpp/releases/tag/b13797) 的 CPU 推理服务。只监听回环地址。没有连接 ToB 生产主机、使用生产凭据或调用云模型。
- 模型权重单独下载，和安装包、岗位包分开。模型启动后，客户端先发连接探测。进入第二步后，选择 `math.ipctx`。用只读 SQLite 连接检查预览前后，确认没有写入组织和团队条目。
- 在窗口点击“导入并重启内核”。确认生成 1 份备份，内核进程更换，组织中有 2 个岗位、2 位员工，团队索引中有 5 条。点击“开始用”，从小协切到小算，经输入框发送 [math-smoke.yaml](../../rust/evals/math-smoke.yaml) 的 `tutor-wrong-work` 原题。
- 分别判断程序是否完成一轮和答案是否通过。要求题目、员工标识、成功轮次和消息数都匹配，回复必须满足原题 3 组必含词，不能出现 2 条禁用语。另核对数学过程，不把连接探测或只出现正确答案的片段计为成功。

## 真实对话和冷启动

| 检查项 | 结果 |
| --- | --- |
| 环境 | [验收脚本 6851194](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/68511947fcd7fbaddf4a4dad6095943850004e02/.github/scripts/mac_c9)，[Qwen3.5-4B Q4_K_M](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/tree/e87f176479d0855a907a41277aca2f8ee7a09523)，启用推理，预算 768，温度 0。模型文件和推理服务均核对 SHA-256。 |
| 纠错 | 小算指出学生的乘积展开为 x² + x − 6，原式是 x² − x − 6。给出 (x − 3)(x + 2) = 0，解为 x = 3 或 x = −2，分别代回原式验算为 0。三组必含词都命中，没有禁用语。 |
| 本轮 | `math-1`，1 步，成功。数据库起止时间相差 312853 毫秒。模型服务记录输入 4476、生成 666，合计 5142 tokens，和客户端显示的总量一致。仅这一轮的结果，不用来比较不同平台的速度。 |
| 退出和恢复 | 通过应用退出快捷键结束客户端，确认子内核退出。重新启动同一安装包，等待新内核，切回小算。窗口能读到刚才的答案。只读复核仍是同一份 2 条消息、1 个轮次和 5 条团队上下文。再次退出，两进程均停止。 |

[该次运行的窗口截图](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52822071881/artifacts/18271815712)共 14 张，按工作流保留 7 天。截图包 SHA-256 为 `23ae5fcf826317b41475d78d6952cb800f3d0b362cc8b3d7c59502f7be9be082`。

### 前几次运行

- [首次定位](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52815995723)在填写模型名前停止。空输入框没有显示脚本预期的占位文字，改用下方按钮定位。应用本身未改动。
- [Qwen3 4B Instruct 2507](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52818723472) 完成了导入和发送，240 秒内没有收到完整回复，窗口里的部分答复误判学生做法正确。此轮未通过。
- [Qwen3.5 4B 关闭推理](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52820485248) 在 238033 毫秒内完成一轮。虽然最后给出了正确的根，开头说“完全正确”，命中禁用语，按原题判失败。
- 最后一次保留相同的应用、岗位包、题目和评分条件，给 CPU 推理预留更长时间。先核实重新启动后的内容，再检查答案，两项都通过才算完成。

## 复验方法与边界

1. 在主分支手动运行 [desktop-package](../../.github/workflows/desktop-package.yml)，等运行成功。记录工作流 run ID，和构建号区分。DMG 与岗位包都应在产物保留期内。
2. 在 Actions 手动运行 [partner-macos-c9](../../.github/workflows/partner-macos-c9.yml)，填写上述 run ID。该作业只在新的 GitHub 托管 Mac 上运行，下载约 2.7 GB 的开源模型文件，使用本地 CPU 和临时存储。普通推送、PR 和发布都不会触发这项验收。
3. 查看日志中的安装包摘要、预览与导入计数、耗时及判分结果。打开截图中的 `10-question`、`11-reply`、`14-history` 核对原题、回复和重开后的界面，完整答复见作业日志。窗口定位依赖系统识别和布局，界面变化可能需要调整脚本。

本次不涉及改变 ToB 的运行配置、服务端和 Partner 内核。未在 Intel Mac 上做模型对话，未验收真实 Ollama 服务、付费端点、长期值守或首次使用者的操作体验。安装共存与模型对话使用不同的托管会话。

三平台的其他记录见 [Windows](acceptance-2026-12-29-partner-windows.md) 和 [云端 Linux](acceptance-2026-12-30-partner-linux.md)。
