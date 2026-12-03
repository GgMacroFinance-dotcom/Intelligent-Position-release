# AI Infra 岗位的示例材料

一个虚构团队的模型部署和用量材料，模型名、卡型号、压测记录、网关日志和价格全是编的，数值不对应任何真实产品。
AI Infra 岗位的冒烟评测（`evals/ai-infra-smoke.yaml`）每题把这个目录铺进员工的工作目录。云主机没有 GPU，
所以这些题都是离线的：读材料、算数、写表和报告，不起真的推理服务。

- `materials/capacity/`：三个模型的结构参数（`models.csv`）和两种卡的显存（`gpus.csv`），给部署选并行方式、估显存和并发。
- `materials/bench/`：压测计划（`plan.md`）和每组配置逐条请求的压测记录（`<config>.jsonl`）。
- `materials/gateway/`：一周的模型网关请求日志和各模型的价格表。

这份说明会跟着材料铺进员工的工作目录，所以这里不写材料里埋了哪些问题；标准答案和出题思路在
`evals/ai-infra-smoke/`、`evals/ai-infra-smoke.yaml` 里，员工看不到。改材料要同时改答案，并在评测记录里写明。
