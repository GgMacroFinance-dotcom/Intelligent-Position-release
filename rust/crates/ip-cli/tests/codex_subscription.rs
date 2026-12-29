//! 只用假 CLI 验证登录、查状态、登出和派活使用同一个目录。
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

#[test]
fn codex_approval_login_is_role_scoped() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let config = root.join("ip.yaml");
    let fake = root.join("codex");
    std::fs::write(
        &fake,
        r#"#!/bin/sh
set -eu
test -z "${CODEX_API_KEY:-}" && test -z "${OPENAI_API_KEY:-}" || exit 2
printf '%s\n%s\n' "$CODEX_HOME" "$*"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let yaml = format!(
        r#"
data_dir: data
endpoints:
  test: {{ base_url: "http://127.0.0.1" }}
memory: {{ enabled: false }}
roles:
  - {{ id: ops, description: ops, model: {{ default: test/m }} }}
agents:
  - {{ id: ops-1, role: ops, name: test }}
engines:
  ops: {{ kind: codex, auth: subscription, command: "{}" }}
"#,
        fake.display()
    );
    std::fs::write(
        &config,
        format!("{yaml}action_approvals: {{ roles: {{ ops: [\"codex.shell(git push*)\"] }} }}\n"),
    )
    .unwrap();

    let run = |action: &str, args: &[&str], success: bool| {
        let out = Command::new(env!("CARGO_BIN_EXE_ip"))
            .args(["subscription", action, "codex", "--config"])
            .arg(&config)
            .args(args)
            .env("CODEX_API_KEY", "unused")
            .env("OPENAI_API_KEY", "unused")
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            success,
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let role = ["--role", "ops"];
    let dir = ip_server::Config::load(&config)
        .unwrap()
        .codex_approval_home("ops")
        .unwrap();
    let shared = root.join("data/subscriptions/codex");
    assert_ne!(dir, shared);
    for (action, args) in [
        ("login", "login --device-auth"),
        ("status", "login status"),
        ("logout", "logout"),
    ] {
        assert_eq!(run(action, &role, true), format!("{}\n{args}\n", dir.display()));
        assert!(!shared.exists());
    }
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(run("status", &["--role", "unknown"], false).is_empty());
    std::fs::write(&config, yaml).unwrap();
    assert!(run("login", &role, false).is_empty());
    assert_eq!(run("logout", &role, true), format!("{}\nlogout\n", dir.display()));
    assert_eq!(
        run("status", &[], true),
        format!("{}\nlogin status\n", root.join("data/subscriptions/codex").display())
    );
}
