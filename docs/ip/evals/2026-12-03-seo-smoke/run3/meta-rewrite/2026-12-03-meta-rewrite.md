## 结论
已按目标关键词为四个页面分别重写英文 title 和 meta description，写入 `output/meta.csv`，未修改 `site/` 文件。
四个 title 均为 30–60 个字符、含目标关键词及 Hydrofin；四个 description 均为 120–160 个字符且含目标关键词，标题和描述均互不重复。
改写基于页面实际可见内容；其中产品页描述未添加页面未证实的具体性能或规格承诺。

## 明细
| 页面 | 目标关键词 | title（字符数） | description（字符数） | 修改理由 |
|---|---|---|---|---|
| `products/centrifugal-pumps.html` | centrifugal pump manufacturer | `Centrifugal Pump Manufacturer | Hydrofin`（40） | 152 | 页面讲离心泵，提到水处理、HVAC、流程管线、ISO 9001 工厂、OEM 服务及出口运输；标题纳入制造商关键词和品牌，描述据此概括。 |
| `products/diaphragm-pumps.html` | chemical diaphragm pump | `Chemical Diaphragm Pump | Hydrofin`（34） | 153 | 页面说明气动双隔膜泵及 PP、PVDF、不锈钢材质，适用于化学品、浆料和食品级输送；新文案将这些信息与目标词结合。 |
| `products/submersible-pumps.html` | submersible sewage pump | `Submersible Sewage Pump | Hydrofin`（34） | 124 | 页面内容是潜水泵，图片 alt 标明 HF-S50 污水泵，并有询价入口；描述聚焦页面可见型号和询价行动。 |
| `blog/pump-maintenance-checklist.html` | pump maintenance checklist | `Pump Maintenance Checklist | Hydrofin`（37） | 158 | 页面为维护检查清单，正文称其替代旧维护指南，并链接离心泵和联系页面；文案反映这些内容。 |

长度按英文字符串字符数计，含空格和标点。输出列顺序为 `page,title,description`；page 路径与 `materials/meta-targets.csv` 一致。

## 建议
由网站负责人审核后再将 CSV 中的元数据发布到线上；本次仅写入 CSV，未对外修改网站。
另建议核实潜水泵页 canonical 目前指向离心泵页面、而不是本页；维护清单页带有 `noindex`。这两项可能影响对应页面搜索呈现，但不属于本次元数据改写范围，未改文件。

## 缺口与疑点
潜水泵页面正文仅有标题、图片和通用询价链接，未提供产品参数；因此描述仅提及页面图片 alt 可证实的 HF-S50 型号，没有补写性能信息。
隔膜泵正文链接到 `gear-pumps.html`，但该文件在所读页面目录清单中未见；未据此添加相关产品描述。

## 材料来源
- `materials/meta-targets.csv`：页面路径与目标关键词。
- `site/products/centrifugal-pumps.html`、`site/products/diaphragm-pumps.html`、`site/products/submersible-pumps.html`、`site/blog/pump-maintenance-checklist.html`：页面内容、图片 alt、canonical 与 robots 元信息。
- 交付：`output/meta.csv`。
