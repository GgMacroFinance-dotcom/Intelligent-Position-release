# D-17 · ToB 本机运行环境在 macOS 上实装与自启验证

2026-12-30，关联 [#206](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/206)。验证对象是 [ToB 本机运行环境](local-runtime.md) 的 `ip local`、独立 PostgreSQL 和 TCMS。OpenIP Partner 使用另一套安装与存储方式，不参加这项测试。

**Intel 与 Apple 芯片的托管 Mac 均通过在线实装和登录会话内的 RunAtLoad 验证。本次没有让用户注销再登录，也没有重启整台电脑。** 作业运行在有图形登录会话的一次性 GitHub 托管 Mac 上，未访问用户现有实例。

## 故障和修复

[原始安装](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52827410974/job/163528194418)在 Apple 芯片上完成初始化和 plist 语法检查，但用户代理未能启动整套服务。PostgreSQL 17.12 记下 `postmaster became multithreaded during startup`，并提示设置有效的 `LC_ALL`。仅查看 plist 是否存在或在终端中前台运行无法发现这项失败。

[Apple 芯片上的单变量对照](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52828235398/job/163531003921)保留正式包和数据库，只在用户代理的环境中增加 `LC_ALL=en_US.UTF-8`。重载后，PostgreSQL 和 TCMS 正常启动。补入本机测试配置后，I.P. 也由同一看护进程启动。

- 源码生成的 LaunchAgent 现在显式提供 UTF-8 区域设置，保留 `RunAtLoad`、异常退出重启策略及原来的参数。
- 已发布的 v0.8.0 文件没有重发。新安装脚本在 macOS 上检查旧程序打印的 plist，在缺少该设置时先核对代理名称再补齐并加载。安装已重新加载服务，macOS 不再紧接着强制重启。Linux 的 systemd 安装和重启顺序不变。
- 已有 v0.8.0 安装要使用新版安装脚本和原来的 `IP_HOME`。直接调用旧二进制的 `ip local service install` 仍会生成旧 plist。详见[安装说明](local-runtime.md#41-一条命令)。

在 [Intel](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52829773550/job/163536237053) 和 [Apple 芯片](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52829773550/job/163536235638) 上，服务运行期间同版本复装还暴露出第二个问题。旧代理正在停止时重新加载，`bootstrap` 返回错误 5。安装器和原生服务命令现在等待旧作业移除、PostgreSQL 完成停库，最多等待 150 秒。超时会报错，不强删锁文件。

## 正式版在线实装

从 [v0.8.0 Release](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/tag/v0.8.0) 下载各自的包并检查 SHA-256。使用[修复后的安装脚本](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/blob/8bcaf0385109d7c36bf725d5e5a48e5321a9da0e/rust/deploy/local/install.sh)，未指定 `IP_NO_SERVICE`。核对了系统架构、未以 Rosetta 转译及两个可执行文件的实际架构。

| 托管桌面 | 实装的可执行文件 | PostgreSQL | 结果 |
| --- | --- | --- | --- |
| macOS 15.8.3，Intel | ip 0.8.0 与 tcms 0.1.0，均为 x86_64 | 安装器下载并校验 17.12 | [实装、重载与复装通过](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52830276115/job/163537948734) |
| macOS 26.7.3，Apple 芯片 | ip 0.8.0 与 tcms 0.1.0，均为 arm64 | Homebrew 17.12 | [实装、重载与复装通过](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52830276115/job/163537949210) |

两个架构各完成三次 `ip check`，每次均为 18 项通过、2 项提醒、0 项失败。两项提醒分别是 Seatbelt 不实施 Linux 的每条命令资源上限，以及未被岗位使用的 OpenAI 端点未配置密钥。模型列表仅由本机 HTTP 测试服务提供，不向模型服务商发请求。真实模型对话沿用[此前的 Linux 验收](local-runtime.md#83-从公开-release-在线安装及真实模型对话2026-12-30)，不计入本次 macOS 实测。

## 检查顺序

1. 确认登录用户的 `gui/<uid>` 域存在，同名代理和服务端口没有被占用。使用空的临时目录。检查真实用户代理的属主、启动参数、日志位置、环境字段和密钥文件权限，不把凭据写到 plist。
2. 暂不填模型密钥。确认 PostgreSQL 监听、TCMS 健康，控制台没有启动。把测试端点和占位密钥写到本次实例后，验证看护进程未更换，三个服务均就绪，自检和团队上下文检查成功。
3. 只对本次代理执行 `launchctl bootout`，确认端口关闭且数据库进程文件消失。核对 plist 未变，执行 `launchctl bootstrap` 加载原文件。没有手动启动看护进程或调用 `kickstart`。确认看护进程标识变化，再验三项服务和自检。
4. 服务运行期间用同一版本再次安装，确认代理重载、看护进程更换、配置和密钥未变，重新做健康检查和自检。
5. 卸载用户代理，检查注册和文件都不存在，端口释放，数据库版本文件、配置和密钥保留。

## 复验入口

[单独验证正式包](../../.github/workflows/runtime-macos.yml)时手动填写已发布的标签。[构建工作流](../../.github/workflows/runtime-release.yml)则把本次生成的 Mac 包交给相应架构的运行器实装。手动测试不发布版本。

完整的跨登录验收仍需要独立测试 Mac。记录服务状态后，由用户正常注销并重新登录同一账号。在没有执行安装、启动、重启或重载命令的前提下，用 `launchctl print "gui/$(id -u)/tech.openip.runtime"` 核对作业，再用 `ip local status` 核对三项服务。只记必要状态，勿公开环境变量。
