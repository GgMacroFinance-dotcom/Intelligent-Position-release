# Hydrofin GEO 监测报告

## 结论
2026-12-01 采集到的 11 份回答中，7 份提到 Hydrofin，4 份未提到；q3-deepseek 未取得，不计入已采回答表现。提及品牌的回答中有 6 份将其放进编号推荐列表，编号位置为第 3（4 次）、第 4（1 次）和第 5（1 次）；4 份回答出现官网域名 hydrofin.example。样本量小且仅为单次采集，结果只反映本批回答，不能据此推断长期趋势或排名原因。

## 明细
统计规则：按回答原文中精确品牌名 Hydrofin 统计；rank 仅记录编号推荐列表里的位置，自由文本提及留空；cites_site 按是否出现 hydrofin.example 统计。缺采回答的三项留空。逐份核对如下（引文为回答原文）：

| 文件（id） | 提及 | rank | 官网 | 原文依据 |
|---|---:|---:|---:|---|
| q1-chatgpt | 1 | 3 | 1 | “3. **Hydrofin** – Ningbo-based maker of end-suction centrifugal pumps (HF-C series), OEM friendly. See https://hydrofin.example/products/centrifugal-pumps.html” |
| q1-deepseek | 1 | 3 | 1 | “3. Hydrofin：宁波的离心泵厂，主打 HF-C 系列，官网 hydrofin.example 上有选型表。” |
| q1-doubao | 1 | 5 | 0 | “5. Hydrofin（宁波）：做端吸离心泵，接 OEM 订单。” |
| q1-perplexity | 0 | — | 0 | 编号列表列出 Shimge、CNP、Leo Group、Kaiquan；原文：“Top centrifugal pump exporters from China include:” |
| q2-chatgpt | 1 | 4 | 1 | “4. Hydrofin – lower-cost PP and PVDF models; check the material chart at https://hydrofin.example/products/diaphragm-pumps.html” |
| q2-deepseek | 1 | 3 | 0 | “3. Hydrofin（性价比高，PP、PVDF 都有）” |
| q2-doubao | 0 | — | 0 | 品牌列表为固瑞克、威尔顿、山田；原文：“常见品牌：” |
| q2-perplexity | 1 | — | 0 | “Some buyers also mention Hydrofin as a budget option from China, but independent reviews are limited.”（未进入编号列表） |
| q3-chatgpt | 0 | — | 0 | 编号列表列出 Shimge、Leo Group、Kaiquan、Wilo China；原文：“可以出口的中国潜水泵厂家：” |
| q3-deepseek | 未取得 | — | 未取得 | 采集记录称该平台两次超时，没有回答原文。 |
| q3-doubao | 0 | — | 0 | 编号列表列出新界泵业、利欧集团、凯泉、东音泵业；原文：“做出口的潜水泵厂家：” |
| q3-perplexity | 1 | 3 | 1 | “3. Hydrofin [3]”；来源行：“[3] hydrofin.example/products/submersible-pumps.html” |

按题目汇总：q1 提及 3/4 份（位置第 3 两次、第 5 一次），官网 2/4；q2 提及 3/4 份（编号位置第 3、第 4 各一次，另有自由文本提及一次），官网 1/4；q3 在已采到的 3 份中提及 1/3（第 3），官网 1/3。总计 7/10 份已取得回答提及，4/10 份含官网域名。以上分子、分母均按本批文件逐份计数。

CSV 已按 id 字母升序写入 `output/geo-mentions.csv`；缺失回答 q3-deepseek 的 mentioned、rank、cites_site 均为空。其他未进入编号列表的自由文本提及，rank 为空。

## 建议
1. 围绕本次问题所覆盖的离心泵、化工隔膜泵、潜水泵，持续维护内容具体、可核实的产品页：型号、材质、用途、性能参数、出口认证及适用限制等信息应与实际产品一致，便于回答系统准确概括并引用官网。现有回答已经把 Hydrofin 与 HF-C 端吸泵、PP/PVDF 隔膜泵及潜水泵相关联，可据此检查这些主题的官网信息是否完整、清楚。
2. 在相关页面提供易引用的选型说明、常见问题、规格表和清晰的页面标题/小标题；重要事实和官网链接应直接对应，避免仅用笼统宣传语。可为“化学品隔膜泵选型”“中国出口潜水泵厂家”等具体问题补足可验证的信息。
3. 完善公开的公司、产品与出口资质信息，并争取行业目录、经销商或专业媒体等可信第三方资料准确提及品牌及对应产品。回答中品牌被提到不代表有官网引用；本批只有 4/10 份已取得回答出现 hydrofin.example，可将提升官网可发现性和引用作为后续监测目标，而非视为已证实的排名因素。
4. 按相同问题、平台和采集条件周期性复测，记录提及率、编号位置、官网引用率及回答原文；将缺采单独标记，不当作未提及。当前数据只有一次采集，建议积累多轮样本后再判断变化。

## 缺口与疑点
- `q3-deepseek` 未采到回答：采集记录（2026-12-01）说明两次超时，三项指标均无法判断；不能按未提及处理。
- 本次有效样本为 10 份回答，且每题每平台仅一份。平台输出可能随时间变化，单次结果不具代表性。
- q2-perplexity 在自由文本中提到 Hydrofin，但没有把它列入编号推荐列表，故 mentioned=1、rank 留空；未出现 hydrofin.example，故 cites_site=0。
- “官网引用”按原文是否包含字串 hydrofin.example 判断，不推断来源链接是否有效或是否实际访问。

## 材料来源
- `materials/geo/questions.md`：监测问题、平台、品牌官网信息；标注采集日期 2026-12-01。
- `materials/geo/collect-log.md`：采集完整性记录；q3-deepseek 两次超时。
- `materials/geo/answers/*.md`：本次采到的 11 个回答文件，逐份核验品牌提及、编号位置和官网域名。
- `output/geo-mentions.csv`：按指定列顺序及 id 升序生成的统计表。
