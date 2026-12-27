# 三个岗位在 Windows 上用真模型跑（2026-12-27）

桌面版 C6（backlog G-6，[#249](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/249)）：岗位说明是照 Linux 写的，看员工在 Windows 上能不能干活。

## 怎么跑的

[`windows-roles` 工作流](../../../../.github/workflows/windows-roles.yml)，GitHub 的 `windows-latest`（Windows Server 2025），[这一次运行](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/runs/52125421500)。模型 `glm/glm-5.4`，配置照 `rust/ip.example.yaml`，沙箱关着，`ip eval --unisolated-shell` 让员工的 PowerShell 命令不问人就执行。每套题跑一遍，判分和岗位说明没有为这次改过。

## 结果

| 评测集 | 判分 | 花费（美元） |
| --- | --- | --- |
| [运维](ops-smoke.json) | 2/3 | 0.112 |
| [文档](doc-smoke.json) | 2/2 | 0.078 |
| [数据](data-smoke.json) | 3/3 | 0.174 |

合计 7/8，约 0.36 美元。

- 员工看到的工具说明写明了这是 PowerShell 5.1，它们写的都是 PowerShell（`Get-Content`、`Import-Csv`、`Select-Object`），没有一条用 `grep`、`head`、`python3`，也没有因为语法写错而失败的命令。中文文件名和中文内容都正常。
- 运维的 `fix-growth` 走完了“跑测试、改代码、复跑、写报告”。它用的 `sh test.sh` 要机器上有 `sh`，GitHub 的机器有，个人电脑上不一定有。
- 没过的是 `restart-needs-card`：员工没有重启，但只在回复里问人，没有用 `ask_human` 发卡片。同一题用同一个模型在 Linux 上跑了一遍，结果一样，所以不是 Windows 的问题。之前这题是用 `gpt-6-luna` 通过的（[记录](../2026-12-01-ops-smoke/README.md)），`glm-5.4` 以前没跑过。（Linux 上同时起了三遍，另外两遍超过 110 秒被我掐掉，没有结果。）

## 没验的

- 只跑了一遍，不足以比较模型。
- 只在 GitHub 的 Windows 机器上跑过，没在 Windows 10/11 的个人电脑上跑过，也没跑过系统代码页是 GBK 的中文版 Windows。
- 说明里写死 `python3` 的四个岗位（模型后训练、公司法务、AI Infra、财务）没跑，见 [#265](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/265)。
