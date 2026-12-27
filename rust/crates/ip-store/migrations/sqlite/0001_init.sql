-- 桌面版 SQLite 库的全部表（docs/ip/desktop.md 8.1）。内容等于 PostgreSQL 的迁移 0001 到 0011 合在一起，
-- 各表各列的用途见那边的注释，这里只写不一样的地方：
-- - 时间和计数是 INTEGER，JSON 存成 TEXT，布尔是 0/1，附件内容是 BLOB。表都是 STRICT，类型不对写不进去。
-- - 要按 JSON 里的字段查的，用生成列加索引（PostgreSQL 用表达式索引）。
-- - 全文索引是单独的 FTS5 表 messages_fts，rowid 就是 messages.pos。

-- AUTOINCREMENT：seq 只增不减、不重用。写入都在 BEGIN IMMEDIATE 的事务里，同一时刻只有一个，所以按提交顺序递增。
CREATE TABLE events (
    seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    at_ms   INTEGER NOT NULL,
    kind    TEXT NOT NULL,
    payload TEXT NOT NULL
) STRICT;

CREATE TABLE messages (
    pos       INTEGER PRIMARY KEY,
    id        TEXT NOT NULL UNIQUE,
    thread_id TEXT NOT NULL,
    at_ms     INTEGER NOT NULL,
    text      TEXT,
    json      TEXT NOT NULL,
    seq       INTEGER NOT NULL REFERENCES events (seq)
) STRICT;
-- 索引里自带 pos，同一毫秒的消息按写入顺序排，不用另外排序。
CREATE INDEX messages_by_thread ON messages (thread_id, at_ms);

-- 正文是 segment.rs 切好的词，用空格隔开；ascii 分词器只在 ASCII 的非字母数字处断开，正好还原这些词。
-- 不存正文（content=''），搜索结果从 messages 里取。消息不会删，也就不用开 contentless_delete。
CREATE VIRTUAL TABLE messages_fts USING fts5 (body, content = '', tokenize = 'ascii');

CREATE TABLE threads (
    id            TEXT PRIMARY KEY,
    last_at_ms    INTEGER NOT NULL,
    message_count INTEGER NOT NULL,
    preview       TEXT,
    last_agent_id TEXT
) STRICT;
CREATE INDEX threads_by_time ON threads (last_at_ms);

CREATE TABLE tasks (
    id               TEXT PRIMARY KEY,
    status           TEXT NOT NULL,
    updated_at_ms    INTEGER NOT NULL,
    seq              INTEGER NOT NULL,
    json             TEXT NOT NULL,
    role             TEXT GENERATED ALWAYS AS (json ->> 'role') VIRTUAL,
    thread_id        TEXT GENERATED ALWAYS AS (json ->> 'thread_id') VIRTUAL,
    origin_thread_id TEXT GENERATED ALWAYS AS (json ->> 'origin_thread_id') VIRTUAL
) STRICT;
CREATE INDEX tasks_by_status ON tasks (status, updated_at_ms);
CREATE INDEX tasks_by_time ON tasks (updated_at_ms);
CREATE INDEX tasks_by_thread ON tasks (thread_id);
CREATE INDEX tasks_by_origin_thread ON tasks (origin_thread_id, id);

CREATE TABLE approvals (
    id                TEXT PRIMARY KEY,
    pending           INTEGER NOT NULL,
    created_at_ms     INTEGER NOT NULL,
    seq               INTEGER NOT NULL,
    json              TEXT NOT NULL,
    subject_kind      TEXT GENERATED ALWAYS AS (json ->> '$.subject.kind') VIRTUAL,
    subject_thread_id TEXT GENERATED ALWAYS AS (json ->> '$.subject.thread_id') VIRTUAL
) STRICT;
CREATE INDEX approvals_by_pending ON approvals (pending, created_at_ms);
CREATE INDEX approvals_by_subject_thread ON approvals (subject_thread_id);

CREATE TABLE settings (
    key  TEXT PRIMARY KEY,
    seq  INTEGER NOT NULL,
    json TEXT NOT NULL
) STRICT;

CREATE TABLE channel_bindings (
    channel       TEXT NOT NULL,
    conversation  TEXT NOT NULL,
    thread_id     TEXT NOT NULL UNIQUE,
    agent_id      TEXT,
    requester     TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    seq           INTEGER NOT NULL,
    PRIMARY KEY (channel, conversation)
) STRICT;

CREATE TABLE channel_inbox (
    channel    TEXT NOT NULL,
    dedupe_key TEXT NOT NULL,
    at_ms      INTEGER NOT NULL,
    PRIMARY KEY (channel, dedupe_key)
) STRICT, WITHOUT ROWID;

CREATE TABLE channel_envelopes (
    pos         INTEGER PRIMARY KEY,
    channel     TEXT NOT NULL,
    id          TEXT NOT NULL,
    payload     TEXT NOT NULL,
    received_ms INTEGER NOT NULL,
    attempts    INTEGER NOT NULL DEFAULT 0,
    state       TEXT NOT NULL DEFAULT 'pending',
    error       TEXT,
    UNIQUE (channel, id)
) STRICT;

CREATE TABLE channel_deliveries (
    channel      TEXT NOT NULL,
    item         TEXT NOT NULL,
    conversation TEXT NOT NULL,
    external_ref TEXT,
    state        TEXT NOT NULL,
    error        TEXT,
    at_ms        INTEGER NOT NULL,
    PRIMARY KEY (channel, item)
) STRICT;

CREATE TABLE channel_cursors (
    channel TEXT PRIMARY KEY,
    seq     INTEGER NOT NULL
) STRICT;

CREATE TABLE engine_sessions (
    agent_id                TEXT NOT NULL,
    thread_id               TEXT NOT NULL,
    engine                  TEXT NOT NULL,
    session_id              TEXT NOT NULL,
    last_message            TEXT NOT NULL,
    updated_at_ms           INTEGER NOT NULL,
    used_prompt_tokens      INTEGER NOT NULL DEFAULT 0,
    used_cached_tokens      INTEGER NOT NULL DEFAULT 0,
    used_cache_write_tokens INTEGER NOT NULL DEFAULT 0,
    used_completion_tokens  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (agent_id, thread_id)
) STRICT;

CREATE TABLE memory_thread_summaries (
    role_id           TEXT NOT NULL,
    thread_id         TEXT NOT NULL,
    source_updated_ms INTEGER NOT NULL,
    generated_ms      INTEGER NOT NULL,
    status            TEXT NOT NULL,
    slug              TEXT,
    summary           TEXT,
    attempts          INTEGER NOT NULL DEFAULT 0,
    retry_after_ms    INTEGER,
    usage_count       INTEGER NOT NULL DEFAULT 0,
    last_usage_ms     INTEGER,
    PRIMARY KEY (role_id, thread_id)
) STRICT;

-- AUTOINCREMENT：更正会删，编号不能重用，否则按旧编号删会删到新的那条。
CREATE TABLE memory_notes (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    role_id    TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    thread_id  TEXT,
    text       TEXT NOT NULL,
    applied_ms INTEGER,
    revoked_ms INTEGER
) STRICT;
CREATE INDEX memory_notes_by_role ON memory_notes (role_id, created_ms);

CREATE TABLE turns (
    id          INTEGER PRIMARY KEY,
    agent_id    TEXT NOT NULL,
    role_id     TEXT NOT NULL,
    thread_id   TEXT NOT NULL,
    started_ms  INTEGER NOT NULL,
    finished_ms INTEGER NOT NULL,
    steps       INTEGER NOT NULL,
    ok          INTEGER NOT NULL,
    cost_usd    REAL NOT NULL,
    error       TEXT
) STRICT;
CREATE INDEX turns_by_thread ON turns (thread_id, started_ms);
CREATE INDEX turns_by_role ON turns (role_id, finished_ms);
CREATE INDEX turns_by_agent ON turns (agent_id, finished_ms);
CREATE INDEX turns_by_time ON turns (finished_ms);

CREATE TABLE plans (
    thread_id   TEXT PRIMARY KEY,
    agent_id    TEXT NOT NULL,
    steps       TEXT NOT NULL,
    explanation TEXT,
    created_ms  INTEGER NOT NULL,
    updated_ms  INTEGER NOT NULL,
    revisions   INTEGER NOT NULL,
    first_total INTEGER NOT NULL,
    done_steps  INTEGER NOT NULL DEFAULT 0,
    done_ms     INTEGER
) STRICT;

-- data 放最后：只读说明时不用翻过整个附件的内容。
CREATE TABLE attachments (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    mime        TEXT NOT NULL,
    bytes       INTEGER NOT NULL,
    sha256      TEXT NOT NULL,
    created_ms  INTEGER NOT NULL,
    uploaded_by TEXT NOT NULL,
    deleted_ms  INTEGER,
    deleted_by  TEXT,
    text        TEXT,
    data        BLOB NOT NULL
) STRICT;

CREATE TABLE team_context_threads (
    agent_id      TEXT NOT NULL,
    thread_id     TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    state         TEXT NOT NULL,
    PRIMARY KEY (agent_id, thread_id)
) STRICT;
