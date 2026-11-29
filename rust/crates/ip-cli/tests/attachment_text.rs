//! PDF、Word 在子进程里转文字（`docs/ip/m2-spec.md` D-56）：用编好的 `ip` 跑隐藏子命令 `attachment-text`，
//! 再走一遍主机起子进程、读输出的路径。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const IP: &str = env!("CARGO_BIN_EXE_ip");
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

fn fixture(name: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ip-server/tests/fixtures");
    std::fs::read(dir.join(name)).unwrap()
}

/// 跑一次子命令，回退出是否成功和 stdout。
fn run(mime: &str, input: &[u8]) -> (bool, String) {
    let mut child = Command::new(IP)
        .args(["attachment-text", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.success(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn the_hidden_subcommand_prints_the_text_and_fails_on_broken_files() {
    assert_eq!(
        run("application/pdf", &fixture("zh-builtin-font.pdf")),
        (
            true,
            "本月居民消费价格同比上涨百分之零点三。\n第二行：核心通胀保持平稳。".into()
        )
    );
    assert_eq!(
        run(DOCX, &fixture("zh.docx")),
        (true, "季度报告\n本月居民消费价格同比上涨 0.3%。\n指标\n数值".into())
    );
    assert_eq!(run("application/pdf", b"%PDF-1.7 broken"), (false, String::new()));
    assert!(!run("text/plain", b"x").0, "别的类型不转");
    // 不出现在帮助里。
    let help = Command::new(IP).arg("--help").output().unwrap();
    assert!(!String::from_utf8_lossy(&help.stdout).contains("attachment-text"));
}

#[tokio::test]
async fn the_host_converts_in_a_child_process() {
    ip_server::attachment_text::use_subprocess(PathBuf::from(IP));
    assert_eq!(
        ip_server::attachment_text::to_text("application/pdf", &fixture("zh-embedded-font.pdf"))
            .await
            .as_deref(),
        Some("本月居民消费价格同比上涨百分之零点三。\nCore inflation 核心通胀 2.9%")
    );
    // 子进程失败只算没转出字，主机照常。
    assert!(
        ip_server::attachment_text::to_text("application/pdf", b"%PDF-1.7 broken")
            .await
            .is_none()
    );
    assert!(
        ip_server::attachment_text::to_text("image/png", b"\x89PNG")
            .await
            .is_none()
    );
}
