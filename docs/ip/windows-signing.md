# Windows 代码签名：申请 SignPath 基金会

> 2026-12-27 写。维护者当天定：先申请 [SignPath 基金会](https://signpath.org/) 给开源项目的免费签名，不批再考虑买 OV 证书。为什么要签、别的办法见 [desktop.md](desktop.md) 第 10 节。
> **还没申请。** 批下来之前，主页和下载页不要写“由 SignPath 签名”。

## 什么时候交

建议等带内核的桌面版公开发布、有一些外部使用痕迹以后再交，现在交很可能不批：

- [条件](https://signpath.org/terms)要求项目**已经按要签名的样子发布过**。带内核的 Windows 安装程序还没发布。
- 可执行程序要有**能查证的声誉**。2026-12-27 本仓库 2 个 star、1 个 fork，0.8.2 的 Windows 安装程序被下载 2 次。别的小项目因为这一条被拒过：[network-speed-monitor](https://github.com/ravi-bhu/network-speed-monitor/issues/32)（2026-10）、[nano-installer](https://github.com/nick2781/nano-installer/pull/43)。看的是 star、贡献者、外部文章和讨论。被拒以后可以再申请。

在那之前的版本不签名，和 0.8.2 一样。

## 条件对照

| 条件 | 现状 |
| --- | --- |
| OSI 认可的许可证，没有商业双许可 | Apache-2.0。驻场和云主机托管是卖服务，不是另一种许可；申请时照实说明 |
| 不含闭源部件，系统库除外 | 依赖都是开源的。安装程序里带了微软的 VC++ 运行库，申请时写明，问清算不算系统库 |
| 从源码可查证地构建 | 有，GitHub Actions 的 `desktop-package` |
| 每次发布由人批准签名 | 要做：维护者当批准人 |
| 所有成员在 GitHub 和 SignPath 开两步验证 | 要维护者确认 |
| 主页和下载页有“Code signing policy” | 批下来以后加，草稿见下 |
| 每个要签的程序写明产品名和版本，几处一致 | `ip_app.exe`、安装程序有；`ip.exe` 没有，要补 |
| 有卸载办法 | 有 |
| 往外发数据要说明 | 规格（desktop.md）定的是不收集使用数据，只连用户配的模型、MCP 服务器和主机，另加查新版。查新版只在人点“检查”时连 `api.github.com`；申请前照当时的代码再核一遍，包括推送 |

发布者会显示成 SignPath Foundation，不是我们的名字。

## 申请时要填的

申请表在 <https://signpath.org/apply>，由维护者自己提交，因为要接受对方的条款。表里具体问什么没看到（页面是动态加载的），先备好这些：

- **Project name**: OpenIP Partner（桌面版的名字，desktop.md 4.5）
- **Repository**: https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release
- **Homepage**: https://openip.space
- **License**: Apache-2.0
- **Download page**: https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases
- **Description**: OpenIP Partner is an open-source desktop app that runs AI "digital workers" on the user's own computer, with the user's own model API key. The Windows installer contains a Flutter app and a Rust kernel, both built from this repository by GitHub Actions.
- **Files to sign**: the Inno Setup installer, the app `OpenIP-Partner.exe` and `ip.exe`.

## 签名说明的草稿

批准以后放到主页和下载页，成员名单由维护者填。隐私那段提交前照代码核对：

> **Code signing policy.** Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).
>
> - Committers and reviewers: …
> - Approvers: …
>
> **Privacy.** This program does not collect usage data. It connects only to the model endpoints, MCP servers and hosts the user configures, and to GitHub when the user clicks “Check” for updates.
