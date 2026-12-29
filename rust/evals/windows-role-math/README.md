# 四个岗位的 Windows 计算回归

在 Windows 的 `rust/` 目录执行 `cargo test --locked -p ip-cli windows_roles::`。工作流 `rust` 的 Windows 作业也会运行这四项测试。测试使用真实的 Windows PowerShell 5.1 和固定命令，不需要模型密钥，不产生模型费用。

每项测试读取 [ip.example.yaml](../../ip.example.yaml) 和原冒烟题，在临时工作目录里只放题目材料。通过 [测试模块](../../crates/ip-cli/src/eval/windows_roles.rs) 调用原有 shell 工具，将子进程 PATH 限定到 PowerShell 和 System32，并断言找不到 python、python3、py、awk、sh。脚本算完后，由 Rust 在工作目录外逐格比较原有标准答案并检查受保护文件未变。

| 岗位 | 题目 | 检查内容 |
|---|---|---|
| 模型后训练 | [sft-data](../post-training-smoke.yaml) | 逐行解析 JSONL、处理坏行、去重、脱敏、切分，核对清单与统计并运行 PowerShell 检查器 |
| 公司法务 | [claims-check](../counsel-smoke.yaml) | 在虚构材料中按日分段计算，付款当日变更本金，按材料核对日期 |
| AI Infra | [gateway-cost](../ai-infra-smoke.yaml) | 失败请求不计费，缺少报价时金额留空，按团队和模型分组 |
| 财务 | [month-close](../finance-smoke.yaml) | 排除借贷失衡凭证，核对科目余额表和利润表，检查正负金额的分位舍入 |

这四个脚本仅用于测试，不打入内核或 I.P. 包。桌面版照常逐条审批。现有 `ip eval` 的 `verify` 由评测机的 `sh` 调度（Windows 开发机可用 Git for Windows），Windows 选 PowerShell 检查器，其他平台继续用原 Python 检查器。桌面用户运行这些岗位不需要安装 Git。

固定脚本能验证工具和计算结果，无法证明模型一定选对命令或写出合格报告。四个岗位还需在单独的无 Python Windows 评测机上用真模型跑完整冒烟题。
