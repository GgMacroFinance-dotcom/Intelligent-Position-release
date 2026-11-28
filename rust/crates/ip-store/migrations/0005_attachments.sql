-- 人随消息发的附件（docs/ip/m2-spec.md D-51）：消息里只记 id、名字、类型和大小，内容在这里。
-- 上传以后不改；没有被哪条消息引用的也留着（上传了没发出去的）。
CREATE TABLE attachments (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    mime        TEXT NOT NULL,
    bytes       BIGINT NOT NULL,
    sha256      TEXT NOT NULL,
    data        BYTEA NOT NULL,
    created_ms  BIGINT NOT NULL,
    uploaded_by TEXT NOT NULL
);
