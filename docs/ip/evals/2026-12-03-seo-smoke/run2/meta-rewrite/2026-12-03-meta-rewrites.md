## 结论
已按目标词和页面实际内容为四页重写英文 title 与 description，并写入 `output/meta.csv`；所有字符长度、关键词包含和互不重复要求均满足。

## 明细
长度按包含空格及标点的字符数计算；关键词按不区分大小写的字面包含检查。以下长度为 title / description：

| 页面 | 修改理由 | Title 长度 | Description 长度 |
|---|---|---:|---:|
| `products/centrifugal-pumps.html` | 标题将目标词“centrifugal pump manufacturer”与 Hydrofin 品牌结合。描述依据页面中的 HF-C 系列、水处理、HVAC、工艺管线及报价链接撰写。 | 40 | 150 |
| `products/diaphragm-pumps.html` | 标题突出“chemical diaphragm pump”目标意图及 Hydrofin。描述贴合页面所述气动双隔膜泵，以及 PP、PVDF、不锈钢材质和化学品、浆料、食品级输送场景。 | 44 | 157 |
| `products/submersible-pumps.html` | 标题直接包含“submersible sewage pump”和品牌。描述围绕页面唯一明确展示的 HF-S50 潜水污水泵，并引导查看详情和联系团队，未补写页面没有的技术规格。 | 34 | 147 |
| `blog/pump-maintenance-checklist.html` | 标题包含“pump maintenance checklist”和 Hydrofin。描述依据页面所述可打印的 12 项清单、密封件、轴承、振动、吸入压力以及服务工程师撰写的信息改写。 | 37 | 155 |

## 建议
潜水泵页面 canonical 当前指向离心泵页面，建议由网站负责人核对并修正 canonical；本次仅写入元数据 CSV，未改动网站文件。隔膜泵页面引用的齿轮泵链接在现有页面材料中未见对应文件，维护清单页面也链接到未见于材料的旧指南；建议由网站负责人核查这些链接。本次不执行站点修改。

## 缺口与疑点
已按要求读取四个对应页面。潜水泵页面没有提供更详细的产品参数，因此描述没有声称具体性能；其产品应用只按目标词和页面名称表达。页面本身存在上述 canonical / 站内链接疑点，但不会影响本次按页面可证实内容撰写。长度计数规则未由请求另行指定，采用常见字符计数，包含空格与标点。

## 材料来源
- `materials/meta-targets.csv`（工作目录文件；本次任务读取）
- `site/products/centrifugal-pumps.html`（工作目录文件；本次任务读取）
- `site/products/diaphragm-pumps.html`（工作目录文件；本次任务读取）
- `site/products/submersible-pumps.html`（工作目录文件；本次任务读取）
- `site/blog/pump-maintenance-checklist.html`（工作目录文件；本次任务读取）
- 产出：`output/meta.csv`
