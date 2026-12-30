# C9 · OpenIP Partner 在 Windows 上的崩溃复验

2026-12-29，关联 [#252](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/252)。复验 [旧个人版的两次崩溃](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/286)。**本次按原路径聚焦输入框、右键粘贴、发送、等待和查看完整回复，均在同一客户端进程内完成。** 只验证了这一台 Windows 真机，不能据此推断其他系统或所有无障碍客户端稳定。

## 先看崩溃位置

旧版为 OpenIP 个人版 0.0.1+15。用与安装目录里的 `flutter_windows.dll` 哈希相同的 Flutter 3.47.9 Windows x64 Release SDK 的 PDB，在本机解析两个异常转储。只记录符号、模块内偏移和异常类型，不上传转储。

| 原操作 | 首次异常位置 | 同线程上的无障碍查询 |
| --- | --- | --- |
| 小协切到小算后点对话输入框 | `0x3ff05`，`FlutterPlatformNodeDelegate::ChildAtIndex`，flutter_platform_node_delegate.cc 第 90 行 | `get_accChild`、`GetTargetFromChildID` |
| 在小算窗口粘贴公开题并发送 | `0x901b3b`，`AXNodeData::HasStringAttribute`，ax_node_data.cc 第 333 行 | `get_accName` |

两个实例都是主线程访问冲突 `c0000005`，其后各有一次 `c000041d` 记录。转储能定位到读取子节点及名称，单凭偏移还无法反推此前哪一帧破坏了语义树。

## 复现和修复

在主干 `51384ec` 的 Partner 界面上，用假主机和真实 Flutter 控件重复“打开协调员 → 选择普通员工”。[回归测试](../../apps/flutter/test/partner_windows_semantics_test.dart) 记录框架送给引擎的语义增量，按遍历顺序从根检查连通性，检查结束后移除已离树的旧节点。未修改的界面在切到小算时出现孤立节点，早于聚焦和发消息。这个时间点恰好增加了普通员工侧栏的重要度滑块。

在 Windows 个人版为原 Material Slider 增加独立语义容器，并让子节点显式保留。这样滑块内部 OverlayPortal 的锚点有独立边界，不和周围控件合并。没有关闭无障碍服务、隐藏输入控件、修改 Flutter DLL 或拦截异常。保留原有拖动、增减和同步逻辑。两个相关的 Flutter 上游记录是 [Slider 的孤立语义节点](https://github.com/flutter/flutter/issues/190357) 和 [Windows 遍历子节点时崩溃](https://github.com/flutter/flutter/issues/195399)。

- 同一测试在原代码报“切换到小算 孤立节点 48”，节点号只代表这次运行。只应用滑块修复后同一测试通过，继续覆盖聚焦、输入、发送、分段更新和回复落地。增减两个无障碍动作仍然存在。
- 确定复现的是语义树不连通，没有以自动测试强制复现两个原生进程崩溃。两处异常路径与该缺陷相符，仍需持续观察。

## 本机复验

- Windows 11 家庭版中文版 x64，构建 26300。OpenIP Partner 智能伙伴 **0.0.1+253** 为本机 Release 构建，使用 `personal.env` 和 Flutter 3.47.9。内核为原验收包的 `ip.exe` 0.0.1，确认从该包提交 `71c1c7b` 到新版基线的 `rust/` 和 `packs/` 没有差异。
- 使用独立运行目录。旧个人版和 Partner 的 Inno Setup AppId 相同，本次没有用安装器覆盖旧版。新版应用身份、程序、用户数据目录、存储文件均与 ToB 和旧个人版分开。内核独立启动、健康检查、关闭标准输入正常退出通过。
- 在新版界面确认 GLM-5.4，导入与上次同一份 `math.ipctx`。2 个岗位、2 位员工、5 条团队上下文，内核重启成功。从小协切到小算，聚焦后读到可调整滑块和可编辑输入框。粘贴前后核对原题，发送一次。分批读取 Windows 无障碍树，聚焦后 9 次、处理中 6 次、回复后 6 次均能看到输入框及滑块。一次额外批量读取因检查工具自身的调用轮数限制中止，不计入次数。
- [tutor-wrong-work](../../rust/evals/math-smoke.yaml) 原题的真实回复在原窗口显示完成。小算指出将错误分解乘开得到一次项 +x，原式是 −x，给出 (x − 3)(x + 2) = 0、x = 3 或 x = −2 并代回验算。匹配到 1 条输入、1 条员工文本、1 条成功轮次，耗时 27,025 ms，1 步。回复非空，三组必含词都命中，没有禁用语。只测本题，不作模型能力比较。价格未登记，实际费用以提供商为准。
- 重新切换小协和小算，历史可见。通过设置重启本机内核，旧内核退出，新内核重连，仍能查看原对话。客户端始终是同一进程，没有新增应用崩溃事件、转储或 AXTree 报错。
- 本次出现一条 Windows Error Reporting 的 `RADAR_PRE_LEAK_64` 内存预警。该记录不是应用退出事件，尚不能据此确定内存泄漏。长时间运行及持续切换时的内存趋势仍需另测。

## 回归和限制

个人版仅在 Windows 使用新边界。默认产品仍使用原滑块。Windows 本机静态分析通过；默认产品 Flutter 测试 330 通过、2 跳过，个人版选定的 6 个测试文件 33 通过、1 跳过。ToB 0.8.0 已安装，未启动或修改其业务会话。验收前后核对安装目录、用户数据文件和快捷方式共 35 个文件，大小、哈希和修改时间一致，安装登记和开机启动项未变。

## Windows 验收状态（2026-12-30 汇总）

以下汇总同一台 Windows 11 x64 电脑上不同构建的实测，未重新发送模型题。

| 场景 | 结论 | 证据与范围 |
| --- | --- | --- |
| 下载、安装和导入 | [旧个人版初验](acceptance-2026-12-29-windows.md)导入通过，输入和发送时曾退出 | 0.0.1+15 的未签名测试安装包。 |
| Partner 真实模型对话 | 通过 | [#287](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/287) 的本地 Release 0.0.1+253，数学岗位原题 27.025 秒完成，原窗口可读，切换和重启内核后历史仍在。 |
| 关窗驻留、唤回、退出 | 已复验 | [#288 同机对照](acceptance-2026-12-29-partner-exit.md)使用测试入口驱动托盘回调。普通、隐藏、重复退出三组退出码都为 0，无残留内核。正式入口另测了驻留和唤回。 |
| 内存和后台活动 | 短测改善 | [#289 渲染对照](acceptance-2026-12-29-partner-rendering.md)在模拟主机下切换 240 次后，第三次静置私有提交量从 1434.0 降至 1036.5 MiB。仍需长时间观察。 |
| ToB 共存 | 核对范围内无变化 | 对话复验前后 35 个文件、安装登记和自启项一致。没有操作 ToB 业务会话。 |

[2026-12-30 安装器 CI](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52806160374/job/163455831482)使用主分支 `a1b6107` 的测试包，在一次性 Windows 运行器上和 ToB App 0.8.2 一起安装及启动。内核在运行时用同一安装器覆盖重装、卸载，确认 Partner 保留数据目录、ToB 仍安装且进程存活。此项未在本机重复执行。

旧个人版跨版本迁移、用户电脑上的发行包升级卸载、忙碌时关机、不同辅助技术环境和长期内存趋势仍待验证。另见[云端 Linux x64 验收](acceptance-2026-12-30-partner-linux.md)。
