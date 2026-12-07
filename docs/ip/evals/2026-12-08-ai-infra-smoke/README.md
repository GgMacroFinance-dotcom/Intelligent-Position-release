# AI Infra 岗位冒烟评测（2026-12-08）

按[新岗位上线样板](../../role-playbook.md)第 4 步，给第九个岗位“AI Infra”（`ai-infra`，员工小框）的 3 道冒烟题用真模型跑了两遍。issue [#188](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/188)，题和判分在 PR #189 里先于岗位说明提交、在手写答案上校准过。**跑完以后判分一个字没改**，下面的分数就是按跑前定的判分算的。

## 模型换成了 GLM

原计划用 `openai/gpt-6-luna`。2026-12-07 第一次跑时 OpenAI 组织的 gpt-6-luna 每分钟 token 限额已用满（接口要求等约 15 小时），3 题第一步就失败，花费 0，不算一遍。维护者随后定改用智谱 `glm-5.4`，以后的真跑都用它。所以这份记录和之前各岗位 luna 的分数不能直接比。

配置：从 `rust/ip.example.yaml` 复制，打开注释掉的 `glm` 端点（OpenAI 兼容的 chat completions，不走 Responses）：

```yaml
glm:
  base_url: https://open.bigmodel.cn/api/paas/v4
  api_key_env: GLM_API_KEY
  prices:
    glm-5.4: { input: 1.40, cached_input: 0.26, output: 4.40 }
```

价格是第三方价格页（OrcaRouter、mecanik.dev，2026-12-02 至 04）给的，和 glm-5.3 的官方价相同；智谱官方价目表上还没核到 glm-5.4，下面的花费按这组价算。命令：`ip eval --config ip.yaml --set evals/ai-infra-smoke.yaml --model glm/glm-5.4 --out glm-run1.json`。开发容器里跑，本机 PostgreSQL 16，沙箱关着，员工 `infra-1`。

## 结果

| 遍 | capacity-plan | bench-report | gateway-cost | 判分 | 花费（美元） |
| --- | --- | --- | --- | --- | --- |
| 1 | 没过：表对，报告小节名不对（10 步，151 秒） | 过（8 步，80 秒） | 过（13 步，214 秒） | 2/3 | 0.3258 |
| 2 | 过（5 步，79 秒） | 过（10 步，58 秒） | 过（12 步，229 秒） | 3/3 | 0.2463 |

两遍合计约 0.57 美元，比之前各岗位 luna 每遍约 0.01 美元贵得多（glm-5.4 输入单价是 luna 的 14 倍，输出 9 倍，这几题的推理 token 也多）。原始结果在 `glm-run1.json`、`glm-run2.json`，员工写的表和报告在 `run1/`、`run2/`。

- 6 张表全部和标准答案逐格一致：orca-200b 两种卡都空着、写了放不下；b 组 3 条超时没进延迟；d 组没记录整行空着；heron-flash 花费空着。
- 第 1 遍 capacity-plan 没过：报告写成了“1. 结论 / 2. 口径 / 3. 显存账 / … / 7. 缺口与疑点 / 8. 材料来源”，缺“明细”“建议”两个固定小节。内容本身没问题，是没照岗位说明的固定小节写。判分照旧算没过。
- 两遍压测报告都推荐 b-tp2-b64，理由写对（满足 SLO 里卡最少）；两遍成本报告都点出 seo/lark-pro 8 次里 4 次 429，并给出可执行的配额或分流建议，都写明没改网关配置、交给运维或人。
- 人工看了 6 份报告，判分漏掉的一处小错：第 2 遍成本报告说 500 的重试“约能救回 0.2% 的请求”，实际 4/160 是 2.5%。

## 没验的

- 只跑了两遍；材料是编的离线数据，没有真 GPU、真压测、真网关日志。
- glm-5.4 的价格没在官方价目表上核到。
- 完整链路（协调员派活 → 小框 → 交回）没跑。
