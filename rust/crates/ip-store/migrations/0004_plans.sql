-- 员工自报的计划（backlog F-24 ④，docs/ip/m2-spec.md D-45）：每个对话一份，员工每调一次 update_plan 整个换掉。
-- first_total 是第一次列的步数、revisions 是改过几次，以后用来核对自报的计划和实际差多少。
CREATE TABLE plans (
    thread_id   TEXT PRIMARY KEY,
    agent_id    TEXT NOT NULL,
    steps       JSONB NOT NULL,
    explanation TEXT,
    created_ms  BIGINT NOT NULL,
    updated_ms  BIGINT NOT NULL,
    revisions   BIGINT NOT NULL,
    first_total BIGINT NOT NULL
);
