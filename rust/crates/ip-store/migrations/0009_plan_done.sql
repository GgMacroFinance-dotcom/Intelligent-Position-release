-- 员工自报计划的速度（backlog F-27 ①）：记下做完的步数最后一次变化的时刻。
-- 主机按“做完最后一步那一刻”的速度估剩下的时间，正在做的那一步已经花的时间从剩下的里扣。
-- 旧行没有这两列的值：done_ms 为空时退回按 updated_ms 算。
ALTER TABLE plans ADD COLUMN done_steps BIGINT NOT NULL DEFAULT 0;
ALTER TABLE plans ADD COLUMN done_ms BIGINT;
