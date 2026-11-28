-- 按执行对话找任务（docs/ip/m2-spec.md D-51）：对话列表要标出哪些是任务的执行对话，
-- 派活、回报时也按对话找任务（task_by_thread）。原来每次都扫整张任务表。
CREATE INDEX tasks_by_thread ON tasks ((json->>'thread_id'));
