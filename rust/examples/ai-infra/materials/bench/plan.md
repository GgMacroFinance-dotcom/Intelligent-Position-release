# 压测计划（11 月 28 日）

同一份请求集（40 条，输入 1k–4k token），每组配置单独压一轮，结果每条请求一行写在 `<config>.jsonl`。
字段：ttft_ms 是首字延迟，e2e_ms 是整条请求耗时，output_tokens 是输出 token 数，status 是 ok 或出错原因。

| config | gpus | max_batch | 压测时长（秒） |
| --- | --- | --- | --- |
| a-tp1-b32 | 1 | 32 | 60 |
| b-tp2-b64 | 2 | 64 | 50 |
| c-tp4-b128 | 4 | 128 | 40 |
| d-tp2-b128 | 2 | 128 | 50 |

SLO：P95 首字延迟不超过 800 毫秒，每 token 延迟的 P50 不超过 30 毫秒。
