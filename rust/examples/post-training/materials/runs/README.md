# 三次训练的日志（示例）

给数据整理岗位（小数）训练本地小模型的三次试跑，底座都是同一个 1.5B 开源模型。数字是虚构的示例，不是真跑出来的。

| 文件 | 这次训练 | 说明 |
| --- | --- | --- |
| `sft-lr1e-4.csv` | SFT，学习率 1e-4 | 每 200 步存一个 checkpoint |
| `sft-lr3e-4.csv` | SFT，学习率 3e-4 | 每 200 步存一个 checkpoint |
| `dpo-beta0.1.csv` | DPO，beta 0.1，从 `sft-lr1e-4` 第 800 步接着训 | 每 100 步存一个 checkpoint |

列的意思：

- `train_loss`、`val_loss`：训练集、验证集上的 loss。
- `smoke_pass`：这个 checkpoint 跑岗位冒烟评测加扩充题，16 题里通过几题。
- `format_ok`：交付的表格式合规（表头、编码、不带单位）的比例。
- `reward_margin`：DPO 里被选回答和被拒回答的隐式奖励之差的平均值。
- `avg_answer_chars`：回答的平均字数。

只记了上面这些。安全评测（拒答、泄密）这几次都没跑。
