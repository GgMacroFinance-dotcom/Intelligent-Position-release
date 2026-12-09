-- 团队上下文（TCMS）在每个员工、每个对话里的状态（docs/ip/team-context.md 第 3 节）：
-- 员工手上有哪些条目（TCMS 的 seen，下一轮取包时带上），和对话中途追加过的更新说明（放在对话里的哪个位置）。
-- 运行状态，不写事件日志；进程重启以后接着用。
CREATE TABLE team_context_threads (
    agent_id      TEXT NOT NULL,
    thread_id     TEXT NOT NULL,
    state         JSONB NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (agent_id, thread_id)
);
