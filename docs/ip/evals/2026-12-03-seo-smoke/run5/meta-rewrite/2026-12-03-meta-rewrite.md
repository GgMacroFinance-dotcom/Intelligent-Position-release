## 结论
已按目标词和对应页面内容完成四页英文 title 与 meta description，表格写入 `output/meta.csv`。四个 title（40、44、41、47 字符）和四个 description（134、160、138、121 字符）均满足长度要求，且各自互不重复。未修改 `site/` 下任何文件。

## 明细
字符数按英文字符串中每个字符计，包含空格和标点；目标关键词匹配不区分大小写。

| 页面 | 目标关键词 | 改写依据与理由 | Title / Description 字符数 |
|---|---|---|---:|
| `products/centrifugal-pumps.html` | centrifugal pump manufacturer | 页面介绍离心泵、HF-C 系列规格和询价入口；标题纳入目标词及 Hydrofin，描述概括水处理、HVAC、工艺管线与页面所述规格/询价支持。 | 40 / 134 |
| `products/diaphragm-pumps.html` | chemical diaphragm pump | 页面说明气动双隔膜泵提供 PP、PVDF、不锈钢材质，用于化学品、浆料及食品级输送；标题突出目标词与材质主题，描述覆盖页面材料与用途，并提及页面的工程师咨询入口。 | 44 / 160 |
| `products/submersible-pumps.html` | submersible sewage pump | 页面展示 HF-S50 潜水污水泵并提供询价入口；标题包含产品型号，描述围绕页面可见的产品信息与询价行动撰写。 | 41 / 138 |
| `blog/pump-maintenance-checklist.html` | pump maintenance checklist | 页面为泵维护检查清单，原描述列出密封件、轴承、振动和吸入压力，并说明每班前检查；标题突出清单和 12 项信息，描述保留页面所列检查主题。 | 47 / 121 |

## 建议
人工确认页面正文与目标词定位后再上线；本次仅提供文案，没有对外发布或改动网站。博客页面当前含 `noindex, follow`，即使更新标题和描述也不等于可被搜索引擎收录；如要调整索引策略，应由网站负责人另行评估和实施。

## 缺口与疑点
本次按要求只对 `meta-targets.csv` 指定的四页改写，未评估网站其他页面。博客页面 HTML 仅展示清单主题，标题中的“12 Checks”及原描述提到的检查事项来自页面现有 meta description，而不是正文清单；建议发布前核对完整页面内容。字符数为本地生成文案的计数，不代表搜索结果中的实际展示宽度。

## 材料来源
- `materials/meta-targets.csv`（本地工作目录文件；读取日期：2026-12-03）：页面路径及目标关键词。
- `site/products/centrifugal-pumps.html`、`site/products/diaphragm-pumps.html`、`site/products/submersible-pumps.html`、`site/blog/pump-maintenance-checklist.html`（本地页面文件；读取日期：2026-12-03）：页面内容及现有元信息。
- `output/meta.csv`：本次交付的英文标题与描述。
