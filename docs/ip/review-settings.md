# 敏感改动的复核范围和仓库设置

对应 [#111 第 7 条](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/111#issuecomment-7270241442)。现有的[九类清单](../../rust/CONTRIBUTING.md#流程)由维护者确认，历史变更单独看 [#140 复核表](review-140.md)。

## 现在能查到什么

2026-12-30 核对主分支 1503f15 时，仓库要求通过 PR 合并和 DCO 检查。最低批准数为 0，未要求代码负责人批准，也没有配置 CODEOWNERS。GitHub 私密漏洞报告已启用，使用 [SECURITY.md](../../SECURITY.md) 指定的渠道。

[review-scope](../../.github/workflows/review-scope.yml) 在 PR 的 Actions 摘要里列出涉及的类别和路径数量。检查只读取合并结果相对基线的增删改路径，不请求审查、不写评论、不修改规则。成功表示脚本完成，不能代表有人批准。未匹配时仍应按实际职责判断。改路径时同时更新[匹配表](../../.github/scripts/review_scope.py)和贡献指南。

本地从仓库根运行 `python3 -I .github/scripts/review_scope.py --test`。要核对具体提交，先将环境变量 `BASE_SHA` 设为目标分支与当前工作分支的共同祖先，再去掉 `--test` 运行。

## 维护者确认人选后如何启用

1. 确认有写权限且愿意负责的工程师或团队，确保作者之外还有人能审。按目录划分职责，在独立 PR 中把真实账号写入 `.github/CODEOWNERS`。不写占位账号。先检查 GitHub 是否报告路径语法错误。
2. 记录现有 main 规则集。保留 DCO 和禁止直接推送的规则，核对 Required reviews 和 Require review from Code Owners。只有有足够审查人手时才调整全分支最低批准数。确认新提交是否需要重新批准，避免旧版本的批准沿用到新代码。
3. 逐项确认必需检查在相关 PR 上都能产生结果。Rust 和 Flutter 工作流按路径触发，不宜把它们各自的同名 check 直接设为所有 PR 的必需检查。不要把 review-scope 当审批状态使用。
4. 用一份不合并的测试 PR 确认会自动请求目标团队、没有独立批准时合并被拦、再推提交后按规则重新审批。另用普通文档 PR 验证不会误拦。若误拦，按保存的记录恢复原规则。
5. 用未登录或外部贡献者视角检查私密报告入口，不要为验证入口发送虚构报告。

这份说明不分配负责人，也不启用线上规则。
