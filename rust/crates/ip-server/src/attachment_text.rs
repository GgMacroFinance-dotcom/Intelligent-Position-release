//! 人发的 PDF、Word（docx）转成文字（`docs/ip/m2-spec.md` D-56，桌面外壳后端适配清单第 6 项第二步）。
//!
//! 上传时转一次，转出来的文字和附件一起存进数据库（迁移 0007），员工的每一轮把它当文字附件交给模型。
//!
//! 解析别人发来的文件可能出错，解析库遇到坏文件还可能 panic；release 版是 `panic = "abort"`，在主机进程里
//! panic 会让整个主机退出，而日常设备就能上传附件。所以 `ip serve` 在子进程里转：主机把内容从 stdin 交给
//! `ip attachment-text <类型>`（同一个程序的隐藏子命令），从 stdout 读文字。子进程限时间、限内存，
//! 崩了、超时了只算没转出文字。没调 [`use_subprocess`] 时（测试、嵌入用）在本进程的阻塞线程里转。
//!
//! 扫描版 PDF 没有文字层，转不出字；加密的、旧的 .doc、表格和幻灯片不转。

use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub use ip_core::{MIME_DOCX, MIME_PDF};

/// 存下的文字最多多少个字；给模型时每个附件只给前 2 万字（`prompt::ATTACHMENT_TEXT_CHARS`）。
pub const MAX_TEXT_CHARS: usize = 500_000;
/// 转一个文件最多等多久。
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// 子进程最多用多少内存（Unix 限地址空间，Windows 限提交的内存）。
pub const MEMORY_LIMIT_BYTES: u64 = 1 << 30;
/// docx 里的正文 XML 最多解压多少字节，挡住解压炸弹。
const MAX_DOCX_XML_BYTES: u64 = 32 << 20;
/// 同时最多转几个文件；日常设备连着传很多 PDF 时，其余的排队，免得同时起一堆子进程把主机内存吃光。
pub const MAX_CONCURRENT: usize = 2;
/// 子进程最多读多少输入：附件本身最大 8 MiB。
const MAX_INPUT_BYTES: u64 = crate::attachments::MAX_BYTES as u64 + 1;
/// 子进程的输出最多读多少字节：文字按每个字最多 4 字节算。
const MAX_OUTPUT_BYTES: u64 = (MAX_TEXT_CHARS * 4) as u64 + 16;

/// docx 的正文 XML 用的命名空间。
const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

static SUBPROCESS: OnceLock<PathBuf> = OnceLock::new();
static PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT);

/// 以后都在子进程里转：`exe` 是能跑 `attachment-text` 子命令的程序（`ip serve` 传它自己）。只设一次。
pub fn use_subprocess(exe: PathBuf) {
    let _ = SUBPROCESS.set(exe);
}

/// 这种类型转不转文字。
pub fn is_document(mime: &str) -> bool {
    mime == MIME_PDF || mime == MIME_DOCX
}

/// 是 docx 吗：zip 文件，里面有 `word/document.xml`。只看文件头和里面的文件名，不解压。
pub fn looks_like_docx(data: &[u8]) -> bool {
    data.starts_with(b"PK\x03\x04") && data.windows(17).any(|w| w == b"word/document.xml")
}

/// 把附件转成文字（主机调）。不是 PDF、docx，或者转不出字时为 `None`；转出来的去掉多余空行、截到 [`MAX_TEXT_CHARS`]。
pub async fn to_text(mime: &str, data: &[u8]) -> Option<String> {
    if !is_document(mime) {
        return None;
    }
    let Ok(_permit) = PERMITS.acquire().await else {
        return None;
    };
    let result = match SUBPROCESS.get() {
        Some(exe) => in_subprocess(exe, mime, data).await,
        None => in_thread(mime, data.to_vec()).await,
    };
    match result {
        Ok(text) => {
            let text = tidy(&text);
            (!text.is_empty()).then_some(text)
        }
        Err(e) => {
            tracing::info!(mime, error = %e, "附件没转出文字");
            None
        }
    }
}

async fn in_subprocess(exe: &std::path::Path, mime: &str, data: &[u8]) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new(exe);
    cmd.arg("attachment-text")
        .arg(mime)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    let (mut child, _job) =
        ip_tools::WindowsProcessTree::spawn_with_memory_limit(&mut cmd, MEMORY_LIMIT_BYTES as usize)
            .map_err(|e| format!("起不来限内存的转文字子进程：{e}"))?;
    #[cfg(unix)]
    let mut child = cmd.spawn().map_err(|e| format!("起不来转文字的子进程：{e}"))?;
    let mut stdin = child.stdin.take().ok_or("拿不到子进程的 stdin")?;
    let mut stdout = child.stdout.take().ok_or("拿不到子进程的 stdout")?;
    let input = data.to_vec();
    let run = async move {
        // 边写边读，免得输出塞满管道时互相等。
        let write = async move {
            let _ = stdin.write_all(&input).await;
            drop(stdin);
        };
        let read = async {
            let mut out = Vec::new();
            (&mut stdout)
                .take(MAX_OUTPUT_BYTES)
                .read_to_end(&mut out)
                .await
                .map(|_| out)
        };
        let ((), out) = tokio::join!(write, read);
        let status = child.wait().await.map_err(|e| e.to_string())?;
        let out = out.map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("转文字的子进程没成功：{status}"));
        }
        String::from_utf8(out).map_err(|_| "子进程输出的不是 UTF-8".to_string())
    };
    tokio::time::timeout(TIMEOUT, run)
        .await
        .map_err(|_| format!("转了 {} 秒还没转完", TIMEOUT.as_secs()))?
}

async fn in_thread(mime: &str, data: Vec<u8>) -> Result<String, String> {
    let mime = mime.to_string();
    let job = tokio::task::spawn_blocking(move || {
        std::panic::catch_unwind(|| extract(&mime, &data)).unwrap_or_else(|_| Err("解析时出错退出了".into()))
    });
    tokio::time::timeout(TIMEOUT, job)
        .await
        .map_err(|_| format!("转了 {} 秒还没转完", TIMEOUT.as_secs()))?
        .map_err(|e| e.to_string())?
}

/// 子进程的入口（`ip attachment-text <类型>`）：先给自己限内存、限 CPU 时间，从 stdin 读内容，把文字写到 stdout。
/// 转不出来时退出码非 0。
pub fn run_child(mime: &str) -> Result<(), String> {
    // Windows 的限制由父进程在子进程恢复运行前设好。
    #[cfg(unix)]
    limit_self();
    let mut data = Vec::new();
    std::io::stdin()
        .take(MAX_INPUT_BYTES)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    let text = extract(mime, &data)?;
    use std::io::Write;
    std::io::stdout()
        .write_all(tidy(&text).as_bytes())
        .map_err(|e| e.to_string())
}

/// 给子进程自己限内存和 CPU 时间；系统不支持的限制就算了。
#[cfg(unix)]
fn limit_self() {
    use nix::sys::resource::{Resource, setrlimit};
    let cpu = TIMEOUT.as_secs();
    #[cfg(not(target_os = "macos"))]
    let _ = setrlimit(Resource::RLIMIT_AS, MEMORY_LIMIT_BYTES, MEMORY_LIMIT_BYTES);
    let _ = setrlimit(Resource::RLIMIT_CPU, cpu, cpu);
}

/// 按类型转文字（在子进程或阻塞线程里跑）。
pub fn extract(mime: &str, data: &[u8]) -> Result<String, String> {
    match mime {
        MIME_PDF => pdf(data),
        MIME_DOCX => docx(data),
        other => Err(format!("{other} 不转文字")),
    }
}

fn pdf(data: &[u8]) -> Result<String, String> {
    let doc = lopdf::Document::load_mem(data).map_err(|e| format!("读不了这个 PDF：{e}"))?;
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    doc.extract_text(&pages).map_err(|e| format!("PDF 里取不出文字：{e}"))
}

fn docx(data: &[u8]) -> Result<String, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| format!("读不了这个 docx：{e}"))?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|e| format!("docx 里没有正文：{e}"))?
        .take(MAX_DOCX_XML_BYTES)
        .read_to_string(&mut xml)
        .map_err(|e| format!("docx 的正文读不出来：{e}"))?;
    let doc = roxmltree::Document::parse(&xml).map_err(|e| format!("docx 的正文不是合法的 XML：{e}"))?;
    let mut out = String::new();
    for node in doc.descendants() {
        if node.tag_name().namespace() != Some(WORD_NS) {
            continue;
        }
        match node.tag_name().name() {
            "t" => out.push_str(node.text().unwrap_or("")),
            "tab" => out.push('\t'),
            "br" | "cr" => out.push('\n'),
            // 段落（包括表格的每个格子）另起一行。
            "p" if !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
            _ => {}
        }
    }
    Ok(out)
}

/// 去掉首尾空白和行尾空白，连着的空行并成一行，截到 [`MAX_TEXT_CHARS`]。
pub fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(line);
    }
    out.chars().take(MAX_TEXT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    // 在独立测试进程里尝试分配，不碰用户文件；同一探针在较宽和较窄的限额下结果应当相反。
    #[tokio::test]
    async fn process_memory_limit_is_applied_before_the_child_runs() {
        const PROBE: &str = "IP_TEST_PROCESS_MEMORY_PROBE";
        if let Ok(mode) = std::env::var(PROBE) {
            let mut buffer = Vec::<u8>::new();
            assert_eq!(buffer.try_reserve_exact(96 << 20).is_ok(), mode == "allow");
            return;
        }
        for (mode, limit) in [("deny", 64 << 20), ("allow", 192 << 20)] {
            let mut cmd = tokio::process::Command::new(std::env::current_exe().unwrap());
            cmd.args([
                "--exact",
                "attachment_text::tests::process_memory_limit_is_applied_before_the_child_runs",
            ])
            .env(PROBE, mode)
            .stdout(std::process::Stdio::piped());
            let (child, _job) = ip_tools::WindowsProcessTree::spawn_with_memory_limit(&mut cmd, limit).unwrap();
            let output = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
                .await
                .unwrap()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && log.contains("1 passed"), "{mode}: {log}");
        }
    }

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn pdfs_with_embedded_and_builtin_chinese_fonts_and_english_turn_into_text() {
        assert_eq!(
            extract(MIME_PDF, &fixture("en.pdf")).map(|t| tidy(&t)).unwrap(),
            "Quarterly report: CPI rose 0.3% month on month.\nSecond line of text.\n\nPage two."
        );
        // 没嵌字体、用 PDF 预置的中文字体（pdf-extract 遇到它会 panic，所以没用它）。
        assert_eq!(
            tidy(&extract(MIME_PDF, &fixture("zh-builtin-font.pdf")).unwrap()),
            "本月居民消费价格同比上涨百分之零点三。\n第二行：核心通胀保持平稳。"
        );
        assert_eq!(
            tidy(&extract(MIME_PDF, &fixture("zh-embedded-font.pdf")).unwrap()),
            "本月居民消费价格同比上涨百分之零点三。\nCore inflation 核心通胀 2.9%"
        );
    }

    #[test]
    fn docx_paragraphs_and_table_cells_become_lines() {
        let data = fixture("zh.docx");
        assert!(looks_like_docx(&data));
        assert_eq!(
            tidy(&extract(MIME_DOCX, &data).unwrap()),
            "季度报告\n本月居民消费价格同比上涨 0.3%。\n指标\n数值"
        );
    }

    #[test]
    fn broken_files_are_errors_not_crashes() {
        assert!(extract(MIME_PDF, b"%PDF-1.7\n this is not really a pdf").is_err());
        assert!(extract(MIME_DOCX, b"PK\x03\x04word/document.xml and garbage").is_err());
        assert!(extract("text/plain", b"x").is_err());
        assert!(!looks_like_docx(b"PK\x03\x04 a zip without a word document"));
        assert!(!looks_like_docx(&fixture("en.pdf")));
    }

    #[test]
    fn tidy_collapses_blank_lines_and_caps_length() {
        assert_eq!(tidy("  a  \n\n\n\nb\n  \nc\n"), "  a\n\nb\n\nc");
        assert_eq!(tidy(&"字".repeat(MAX_TEXT_CHARS + 10)).chars().count(), MAX_TEXT_CHARS);
    }

    #[tokio::test]
    async fn in_thread_conversion_skips_other_types_and_empty_results() {
        assert!(to_text("text/plain", b"x").await.is_none());
        assert!(to_text(MIME_PDF, b"%PDF- broken").await.is_none());
        assert_eq!(
            to_text(MIME_DOCX, &fixture("zh.docx")).await.as_deref(),
            Some("季度报告\n本月居民消费价格同比上涨 0.3%。\n指标\n数值")
        );
    }
}
