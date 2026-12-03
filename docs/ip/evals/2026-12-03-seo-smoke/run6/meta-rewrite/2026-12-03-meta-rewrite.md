## 结论
已为四个指定页面重写英文 title 和 meta description，并写入 `output/meta.csv`；四个 title、四个 description 均互不重复且符合指定长度及关键词要求。仅新增交付文件，未修改 `site/` 下文件。

## 明细
长度按英文字符数（含空格和标点）计算，目标词按不区分大小写核对。

| 页面 | 为什么这样改 |
|---|---|
| `products/centrifugal-pumps.html` | Title 用目标词 “centrifugal pump manufacturer” 并带 Hydrofin；描述围绕页面的 HF-C 端吸泵、用途及现有页面所述 OEM 和出口服务，避免偏离产品主题。Title 40 字符，description 158 字符。 |
| `products/diaphragm-pumps.html` | Title 包含目标词 “chemical diaphragm pump” 及品牌；描述聚焦页面现有信息中的 PP、PVDF、不锈钢材质、化学品/浆料/食品级液体输送，并以工程师咨询作收尾。Title 34 字符，description 150 字符。 |
| `products/submersible-pumps.html` | Title 包含目标词 “submersible sewage pump” 及品牌；描述对应页面图片替代文本中的 HF-S50 潜水污水泵，并以污水应用和选型联系为主题。Title 34 字符，description 154 字符。 |
| `blog/pump-maintenance-checklist.html` | Title 包含目标词 “pump maintenance checklist” 及品牌；描述依据页面的检查清单主题及原有说明，列出密封件、轴承、振动和吸入压力等 12 项检查内容。Title 37 字符，description 142 字符。 |

## 建议
将交付的 title 和 description 由网站负责人审核后再部署；本次未对线上网站或 `site/` 文件作任何更改。

## 缺口与疑点
未发现影响本次改写的材料缺口。潜水泵页的正文信息较少，相关描述限于页面明确标示的 HF-S50 潜水污水泵及污水应用，不扩写未提供的性能参数。

## 材料来源
- `materials/meta-targets.csv`：页面路径及目标关键词。
- `site/products/centrifugal-pumps.html`、`site/products/diaphragm-pumps.html`、`site/products/submersible-pumps.html`、`site/blog/pump-maintenance-checklist.html`：页面内容核对。
- `output/meta.csv`：本次交付表。
