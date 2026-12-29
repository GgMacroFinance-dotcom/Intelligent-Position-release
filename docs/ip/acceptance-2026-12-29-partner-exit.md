# Windows Partner 托盘退出复验

2026-12-29，关联 [#252](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/252)。这次检查[输入与发送复验](acceptance-2026-12-29-partner-windows.md)结束后出现的退出异常。

## 故障与改动

旧个人版和 Partner 的两份本机转储都在 Flutter 3.47.9 Windows x64 Release 的 `FlutterWindowsView::GetEngine` 读取地址 0x10，模块偏移 0x1e220。栈顶返回地址在 `FlutterDesktopViewControllerHandleTopLevelWindowProc`，栈内还有销毁窗口与控制器的调用痕迹。与之前的无障碍树异常位置不同。

window_manager 0.5.2 在 Windows 上用 PostQuitMessage 结束消息循环，此时原生窗口可能仍存在。Partner 在 COM 清理前显式调用已有的 Destroy，让 OnDestroy 先清空控制器，再销毁窗口。销毁中重入的消息不会再转发给半销毁的 Flutter view。收到字体变更时也先检查控制器。ToB 不启用新的销毁顺序。

## 同机对照

主线基准 0be9f43。使用独立 Release 测试入口，复用正式的 AppState、DesktopShell、SystemTray、SystemWindow 和同一份 ip.exe。使用临时数据目录、内存存储及占位模型配置，不发送对话。通过原生窗口关闭和托盘菜单回调驱动，观察进程退出码并核对每轮的内核子进程。没有手动点击系统托盘菜单。

| Windows Runner | 操作 | 客户端退出码 | 残留内核 |
|---|---|---|---|
| 基准 | 连接本机、关窗驻留、重新显示、退出 | 0xc000041d | 无 |
| 修改后 | 同上 | 0 | 无 |
| 修改后 | --hidden 启动、连接、显示、退出 | 0 | 无 |
| 修改后 | 关窗驻留、显示、再隐藏和显示、重复请求退出 | 0 | 无 |

复验时应确认关窗后客户端和内核仍在，恢复后仍连接，选择退出后两者都结束。静默启动时还应确认没有弹出主窗口。此记录限一台 Windows 电脑、内核空闲时退出，未覆盖忙碌任务、系统关机或升级安装。
