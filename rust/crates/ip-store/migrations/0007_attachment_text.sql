-- 人发的 PDF、Word 转出来的文字（docs/ip/m2-spec.md D-56）：上传时在子进程里转一次存下，员工的每一轮把它当文字附件交给模型。
-- 空的表示没有转：不是 PDF、Word，没转出字（扫描件、加密的、坏文件），或者是这个版本以前上传的。
ALTER TABLE attachments ADD COLUMN text TEXT;
