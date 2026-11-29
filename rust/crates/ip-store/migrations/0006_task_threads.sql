-- 按对话找任务的两条索引（桌面外壳后端适配清单第 15 项）。原来这两种查法都要扫整张 tasks 表的 JSON，
-- 开发机上 2 万个任务时一次约 2.6 毫秒（`ip bench store`），而且随任务数线性变慢：
-- - task_by_thread：员工的一轮失败时找这个对话的任务标受阻、派活时算委派层级、Slack 回复顺着任务往上找绑定；
-- - tasks_from_thread：任务回报时看同一个派活对话里还有几个没做完，按任务 id 排。
-- 表达式要和 lib.rs 里查询的写法一字不差，规划器才认得出；tests.rs 的 task_lookups_use_indexes 盯着这一点。
CREATE INDEX tasks_by_thread ON tasks ((json->>'thread_id'));
CREATE INDEX tasks_by_origin_thread ON tasks ((json->>'origin_thread_id'), id);
