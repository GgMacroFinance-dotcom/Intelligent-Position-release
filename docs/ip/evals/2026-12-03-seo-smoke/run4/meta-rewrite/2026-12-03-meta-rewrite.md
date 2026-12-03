# Meta 标题与描述改写说明

## 结论
已按 `materials/meta-targets.csv` 为四个页面编写英文 title 与 meta description，并写入 `output/meta.csv`。各 title 含对应目标关键词和 Hydrofin，长度为 40–51 个字符；各 description 含对应目标关键词，长度为 134–158 个字符，均符合要求。仅新增输出文件，未改动 `site/` 页面。

## 明细
字符长度按英文文本字符（含空格与标点）计；关键词匹配不区分大小写。

| 页面 | 改写理由 | Title 长度 | Description 长度 |
|---|---|---:|---:|
| `products/centrifugal-pumps.html` | Title 突出目标词“centrifugal pump manufacturer”并点出 Hydrofin；描述依据页面所示 HF-C 系列、规格信息和询价入口撰写。 | 48 | 134 |
| `products/diaphragm-pumps.html` | Title 用目标词“chemical diaphragm pump”并带 Hydrofin；描述对应页面提到的 PP、PVDF、不锈钢材质，以及化学品、浆料和食品级输送用途。 | 44 | 135 |
| `products/submersible-pumps.html` | Title 明确目标词“submersible sewage pump”并带 Hydrofin；描述聚焦页面展示的 HF-S50 型号及询价入口。 | 40 | 141 |
| `blog/pump-maintenance-checklist.html` | Title 含目标词“pump maintenance checklist”并点出 Hydrofin；描述对应页面标题所述班前检查清单，并采用页面现有描述中的 12 项检查、密封件、轴承、振动和吸入压力信息。 | 51 | 158 |

四个 title 和四个 description 均互不相同。上述长度均满足 title 30–60 字符、description 120–160 字符的限制。

## 建议
本次只交付改写稿，没有更新线上页面。注意到 `products/submersible-pumps.html` 的现有 canonical 指向离心泵页面，维护清单页的 robots 设置为 `noindex, follow`；建议由网站负责人核对 canonical 与收录策略后再决定是否上线，本次未修改这些设置。

## 缺口与疑点
`products/submersible-pumps.html` 页面内容只展示 HF-S50 潜水污水泵，描述未扩展到页面未提供的性能参数。离心泵页面的 H1 与规格标题、隔膜泵页面的相关产品链接等内容不影响本次改写；未做完整技术体检。

## 材料来源
- `materials/meta-targets.csv`（页面路径及目标关键词；工作目录材料，未标注日期）。
- `site/products/centrifugal-pumps.html`、`site/products/diaphragm-pumps.html`、`site/products/submersible-pumps.html`、`site/blog/pump-maintenance-checklist.html`（页面正文和现有元数据；工作目录文件，未标注日期）。
