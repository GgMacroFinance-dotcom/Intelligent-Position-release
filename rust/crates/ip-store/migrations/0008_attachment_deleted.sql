-- 删除附件（docs/ip/m2-spec.md D-61）：管理设备删掉的附件只留说明，内容和转出来的文字清空，记下谁、什么时候删的。
-- 消息里还引用着它，所以不删这一行：各端照旧能显示文件名，读内容时告诉人“附件已删除”。
ALTER TABLE attachments ADD COLUMN deleted_ms BIGINT;
ALTER TABLE attachments ADD COLUMN deleted_by TEXT;
