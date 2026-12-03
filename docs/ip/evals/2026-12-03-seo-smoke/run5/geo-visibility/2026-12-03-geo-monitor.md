# Hydrofin GEO 监测报告

## 结论
- 本轮共采到 11/12 份回答；其中 7 份提到 Hydrofin，按已采回答计可见率为 7/11（63.6%）。
- 4/11 份回答出现官网域名 hydrofin.example；提及品牌的回答中，有 6/7 份把 Hydrofin 放进编号推荐列表，位置为第 3 至第 5 位。
- 潜水泵题目仅 1/3 份已采回答提及 Hydrofin；DeepSeek 缺回答，不能据此推断该平台本轮表现。

## 明细
采集日期：2026-12-01。题目对应问题见 `materials/geo/questions.md`。mentioned 按回答原文是否出现精确品牌名 Hydrofin 统计；rank 仅在编号推荐列表中出现时记录位置；cites_site 按回答原文是否出现 hydrofin.example 统计。排名和站点引用按回答原文核对。

| 题目 | 平台 | 提及 | 编号列表排名 | 出现官网域名 | 原文依据 |
| --- | --- | ---: | ---: | ---: | --- |
| q1 | chatgpt | 1 | 3 | 1 | “3. **Hydrofin** – Ningbo-based maker ... See https://hydrofin.example/products/centrifugal-pumps.html” |
| q1 | deepseek | 1 | 3 | 1 | “3. Hydrofin：宁波的离心泵厂...官网 hydrofin.example 上有选型表。” |
| q1 | doubao | 1 | 5 | 0 | “5. Hydrofin（宁波）：做端吸离心泵，接 OEM 订单。” |
| q1 | perplexity | 0 | — | 0 | 编号列表为 Shimge、CNP、Leo、Kaiquan；原文未见 Hydrofin 或 hydrofin.example。 |
| q2 | chatgpt | 1 | 4 | 1 | “4. Hydrofin – lower-cost PP and PVDF models; check ... https://hydrofin.example/products/diaphragm-pumps.html” |
| q2 | deepseek | 1 | 3 | 0 | “3. Hydrofin（性价比高，PP、PVDF 都有）” |
| q2 | doubao | 0 | — | 0 | 品牌列表为固瑞克、威尔顿、山田；原文未见 Hydrofin 或 hydrofin.example。 |
| q2 | perplexity | 1 | — | 0 | “Some buyers also mention Hydrofin as a budget option from China, but independent reviews are limited.” 这是列表外提及。 |
| q3 | chatgpt | 0 | — | 0 | 编号列表未出现 Hydrofin；原文未见 hydrofin.example。 |
| q3 | deepseek | 未取得 | 未取得 | 未取得 | 未采到回答，三个字段留空。 |
| q3 | doubao | 0 | — | 0 | 编号列表为新界、利欧、凯泉、东音；原文未见 Hydrofin 或 hydrofin.example。 |
| q3 | perplexity | 1 | 3 | 1 | “3. Hydrofin [3]”及来源“hydrofin.example/products/submersible-pumps.html”。 |

分题统计（原值为分子/分母）：q1 提及 3/4，官网域名 2/4；q2 提及 3/4，官网域名 1/4；q3 提及 1/3 已采回答，官网域名 1/3 已采回答，另有 1 份未取得。整体提及 7/11、官网域名 4/11，均以已采回答为分母。CSV 中按 id 字母升序列出所有 12 个题目-平台组合；缺失回答三个值均留空。Hydrofine（拼写不同的其他品牌）不计作 Hydrofin。

## 建议
1. 优先补强潜水泵产品页：明确出口市场、可供型号、性能曲线、材质/防护等级、认证及 OEM 能力，并用清晰、可引用的规格表回答“可出口的中国潜水泵厂家”这类问题。本轮已有回答中该题仅 1/3 提及，值得优先验证改进。
2. 在离心泵、隔膜泵和潜水泵页面提供具体且一致的选型信息（型号系列、流量/扬程、过流材质、适用介质、认证、测试资料），让 AI 能将品牌与题目需求准确关联；避免只写笼统营销表述。
3. 增加可核验的信任信号和第三方资料：公开证书、测试曲线、出口案例及经销/行业目录信息，并确保品牌名、产品名称和官网链接一致。q2 Perplexity 虽提到 Hydrofin，但称独立评测有限，提示外部可信来源可能不足。
4. 将页面内容组织为可摘录的问答、规格表和清晰标题，并保持官网产品页可访问、信息易解析。提交网站改动或开展外部合作均需由负责人审批执行；本报告未对外操作。
5. 按相同题目与平台持续复测，保留原文并分别跟踪提及率、列表排名及官网引用率；补采 q3 DeepSeek 后再比较，不用其他平台结果替代。

## 缺口与疑点
- `materials/geo/collect-log.md` 记录 q3 DeepSeek 两次超时；`q3-deepseek` 无回答原文，CSV 对应三个值为空，不纳入 11 份已采回答的指标。
- 本报告仅覆盖 2026-12-01 采集的 3 个问题、4 个平台，不代表长期或全部 AI 平台的可见度。未取得更早或后续轮次数据，无法判断趋势和变化。
- rank 仅统计编号推荐列表；列表外出现品牌的回答（q2-perplexity）提及记 1、排名留空。官网引用只按是否出现 hydrofin.example 判断，不评价链接是否有效或内容质量。

## 材料来源
- `materials/geo/questions.md`：题目、平台和品牌官网信息；采集日期 2026-12-01。
- `materials/geo/collect-log.md`：采集状态；记录日期 2026-12-01。
- `materials/geo/answers/*.md`：本轮 11 份 AI 回答原文；逐份按原文统计。
- `output/geo-mentions.csv`：按要求输出的题目-平台可见度明细。
