//! 从示例配置 `ip.example.yaml` 生成本机运行环境的 `ip.yaml`（`docs/ip/local-runtime.md` 第 4 节）。
//!
//! 按行改文字而不是解析再写回，示例里的注释（每一项怎么配）都留着。每一处改动都要求在示例里恰好出现一次，
//! 示例改了格式时这里直接报错（测试里也会失败），不会悄悄生成一份不对的配置。

use std::path::Path;

use anyhow::{Result, bail};

/// 本机用哪种工具沙箱（D-73）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalSandbox {
    /// Linux 上有 bwrap。
    Bubblewrap,
    /// macOS 上有 /usr/bin/sandbox-exec。
    Seatbelt,
    /// 都没有：不隔离。
    None,
}

impl LocalSandbox {
    /// 看这台电脑上有什么。
    pub fn detect(has_bwrap: bool) -> Self {
        if has_bwrap {
            Self::Bubblewrap
        } else if cfg!(target_os = "macos") && std::path::Path::new("/usr/bin/sandbox-exec").is_file() {
            Self::Seatbelt
        } else {
            Self::None
        }
    }
}

pub struct Params<'a> {
    /// 员工工作目录等，写成绝对路径。
    pub data_dir: &'a Path,
    /// 示例数据 `examples/macro-data` 所在的目录（发布包的 `share/`，源码里的 `rust/`）。
    pub share: &'a Path,
    /// `macro-mcp` 目录；没有时宏观取数的 MCP 服务器照示例写，启动时连不上只是这几个工具用不了。
    pub macro_mcp: Option<&'a Path>,
    /// 工具沙箱：没有 bubblewrap 时 macOS 上改成 seatbelt，别的改成 none。
    pub sandbox: LocalSandbox,
    /// tcms serve 的 MCP 地址。
    pub tcms_url: &'a str,
    /// 每个岗位：I.P. 的岗位 id 和放 TCMS 令牌的环境变量。
    pub tcms_roles: &'a [(String, String)],
}

pub fn render(example: &str, p: &Params) -> Result<String> {
    let mut lines: Vec<String> = example.lines().map(str::to_string).collect();

    replace_one(
        &mut lines,
        "data_dir",
        |l| l.starts_with("data_dir:"),
        |_| {
            format!(
                "data_dir: {}            # 本机运行环境生成（ip local init）",
                yaml_str(&p.data_dir.display().to_string())
            )
        },
    )?;

    let demo = p.share.join("examples").join("macro-data");
    replace_one(
        &mut lines,
        "path: ./examples/macro-data",
        |l| l.trim() == "path: ./examples/macro-data",
        |l| format!("{}path: {}", indent(l), yaml_str(&demo.display().to_string())),
    )?;

    if let Some(dir) = p.macro_mcp {
        let js = dir.join("bin").join("whichapi-macro.js");
        replace_one(
            &mut lines,
            "../macro-mcp/bin/whichapi-macro.js",
            |l| l.contains("../macro-mcp/bin/whichapi-macro.js") && !l.trim_start().starts_with('#'),
            |l| {
                l.replace(
                    "../macro-mcp/bin/whichapi-macro.js",
                    &yaml_str(&js.display().to_string()),
                )
            },
        )?;
    }

    let replacement = match p.sandbox {
        LocalSandbox::Bubblewrap => None,
        LocalSandbox::Seatbelt => Some(
            "mode: seatbelt                  # macOS：员工的 shell 命令在系统自带的 sandbox-exec 里跑，只能写工作目录（docs/ip/local-runtime.md 第 6 节）",
        ),
        LocalSandbox::None => Some(
            "mode: none                      # 这台电脑上没有 bubblewrap：员工的 shell 命令不隔离，以你的身份直接运行（docs/ip/local-runtime.md 第 6 节）",
        ),
    };
    if let Some(text) = replacement {
        replace_one(
            &mut lines,
            "sandbox.mode: bubblewrap",
            |l| l.trim_start().starts_with("mode: bubblewrap"),
            |l| format!("{}{text}", indent(l)),
        )?;
    }

    if !p.tcms_roles.is_empty() {
        let at = position_one(&lines, "mcp_servers:", |l| l == "mcp_servers:")?;
        let mut block = vec![
            "  # 团队上下文系统（本机运行环境的 tcms serve，ip local init 生成；每个岗位一个令牌，放在 secrets.env）"
                .to_string(),
        ];
        let names = server_names(p.tcms_roles);
        for ((role, env), name) in p.tcms_roles.iter().zip(&names) {
            block.push(format!("  {name}:"));
            block.push(format!("    url: {}", yaml_str(p.tcms_url)));
            block.push(format!("    bearer_token_env: {env}"));
            block.push(format!("    roles: [{role}]"));
            block.push("    timeout_secs: 30".to_string());
        }
        lines.splice(at + 1..at + 1, block);

        if lines.iter().any(|l| l.starts_with("team_context:")) {
            bail!("示例配置里已经有 team_context，本机运行环境不知道怎么合并，请改 config_gen.rs");
        }
        lines.push(String::new());
        lines.push(
            "# 团队上下文（本机运行环境生成，docs/ip/team-context.md）：每个岗位从本机的 tcms 取上下文包。".to_string(),
        );
        lines.push("team_context:".to_string());
        lines.push("  budget_tokens: 4000".to_string());
        lines.push("  roles:".to_string());
        for ((role, _), name) in p.tcms_roles.iter().zip(&names) {
            lines.push(format!("    {role}: {{ server: {name} }}"));
        }
    }

    let mut out = lines.join("\n");
    out.push('\n');
    Ok(out)
}

/// MCP 服务器名最长 24 个字符（`ip-mcp` 的 `check_name`），而岗位 id 可能很长（`post-training-engineer`）。
/// 写成 `tcms-<岗位>`，太长时截短再加序号，保证不重名、不含 `__`。
pub fn server_names(roles: &[(String, String)]) -> Vec<String> {
    const MAX: usize = 24;
    let mut taken = std::collections::HashSet::new();
    roles
        .iter()
        .enumerate()
        .map(|(i, (role, _))| {
            let full = format!("tcms-{role}");
            let name = if full.len() <= MAX && !taken.contains(&full) {
                full
            } else {
                let suffix = format!("-{}", i + 1);
                let mut short: String = full.chars().take(MAX - suffix.len()).collect();
                while short.ends_with(['-', '_']) {
                    short.pop();
                }
                short + &suffix
            };
            let name = name.replace("__", "_");
            taken.insert(name.clone());
            name
        })
        .collect()
}

fn position_one(lines: &[String], what: &str, matches: impl Fn(&str) -> bool) -> Result<usize> {
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| matches(l))
        .map(|(i, _)| i)
        .collect();
    match hits.as_slice() {
        [i] => Ok(*i),
        [] => bail!("示例配置里找不到 `{what}`，示例的格式变了，请同步改 config_gen.rs"),
        _ => bail!("示例配置里 `{what}` 出现了 {} 次，不知道改哪一处", hits.len()),
    }
}

fn replace_one(
    lines: &mut [String],
    what: &str,
    matches: impl Fn(&str) -> bool,
    with: impl Fn(&str) -> String,
) -> Result<()> {
    let i = position_one(lines, what, matches)?;
    lines[i] = with(&lines[i]);
    Ok(())
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// YAML 双引号字符串。
fn yaml_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../../ip.example.yaml");

    fn roles() -> Vec<(String, String)> {
        let config = ip_server::Config::from_yaml(EXAMPLE).unwrap();
        config
            .roles
            .iter()
            .map(|r| (r.id.to_string(), super::super::home::tcms_token_env(r.id.as_str())))
            .collect()
    }

    /// 生成的配置能通过和 `ip serve` 一样的校验，路径都换成了绝对路径，每个岗位都接上了团队上下文。
    #[test]
    fn rendered_example_is_valid() {
        let dir = tempfile_dir();
        let share = dir.join("share 目录");
        let mcp = dir.join("macro-mcp");
        let roles = roles();
        assert!(roles.len() >= 2, "示例里应该有好几个岗位");
        let text = render(
            EXAMPLE,
            &Params {
                data_dir: &dir.join("data"),
                share: &share,
                macro_mcp: Some(&mcp),
                sandbox: LocalSandbox::None,
                tcms_url: "http://127.0.0.1:7341/mcp",
                tcms_roles: &roles,
            },
        )
        .unwrap();
        let path = dir.join("ip.yaml");
        std::fs::write(&path, &text).unwrap();
        let config = ip_server::Config::load(&path).unwrap();
        config.validate().unwrap();
        assert_eq!(config.data_dir, dir.join("data"));
        assert_eq!(config.data_sources["demo"].path, share.join("examples/macro-data"));
        assert!(text.contains(&format!("{}", mcp.join("bin/whichapi-macro.js").display())));
        assert!(text.contains("mode: none"));
        for ((role, env), name) in roles.iter().zip(server_names(&roles)) {
            assert!(name.len() <= 24 && !name.contains("__"), "{name}");
            let server = &config.mcp_servers[&name];
            assert_eq!(server.bearer_token_env.as_deref(), Some(env.as_str()));
            let tc = &config.team_context.roles[&ip_core::RoleId::from(role.as_str())];
            assert_eq!(tc.server, name);
        }
        // 示例里的注释都还在。
        assert!(text.contains("# 组织配置示例"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_bubblewrap_when_available() {
        let dir = tempfile_dir();
        let text = render(
            EXAMPLE,
            &Params {
                data_dir: &dir,
                share: &dir,
                macro_mcp: None,
                sandbox: LocalSandbox::Bubblewrap,
                tcms_url: "http://127.0.0.1:7341/mcp",
                tcms_roles: &[],
            },
        )
        .unwrap();
        let config = ip_server::Config::from_yaml(&text).unwrap();
        config.validate().unwrap();
        assert!(text.contains("mode: bubblewrap"));
        assert!(text.contains("../macro-mcp/bin/whichapi-macro.js"));
        assert!(!text.lines().any(|l| l.starts_with("team_context:")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seatbelt_on_macos() {
        let dir = tempfile_dir();
        let text = render(
            EXAMPLE,
            &Params {
                data_dir: &dir,
                share: &dir,
                macro_mcp: None,
                sandbox: LocalSandbox::Seatbelt,
                tcms_url: "http://127.0.0.1:7341/mcp",
                tcms_roles: &[],
            },
        )
        .unwrap();
        let config = ip_server::Config::from_yaml(&text).unwrap();
        config.validate().unwrap();
        assert_eq!(config.sandbox.mode, ip_server::config::SandboxMode::Seatbelt);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drifted_example_is_an_error() {
        let dir = tempfile_dir();
        let p = Params {
            data_dir: &dir,
            share: &dir,
            macro_mcp: None,
            sandbox: LocalSandbox::Bubblewrap,
            tcms_url: "http://127.0.0.1:7341/mcp",
            tcms_roles: &[],
        };
        let err = render("roles: []\n", &p).unwrap_err().to_string();
        assert!(err.contains("data_dir"), "{err}");
        let twice = "data_dir: ./a\ndata_dir: ./b\n";
        assert!(render(twice, &p).unwrap_err().to_string().contains("2 次"));
    }

    #[test]
    fn server_names_fit_and_differ() {
        let roles: Vec<(String, String)> = ["macro", "post-training-engineer", "post-training-engineer-2", "a__b"]
            .iter()
            .map(|r| (r.to_string(), String::new()))
            .collect();
        let names = server_names(&roles);
        assert_eq!(names[0], "tcms-macro");
        assert_eq!(names[1], "tcms-post-training-eng-2");
        assert_eq!(names[2], "tcms-post-training-eng-3");
        assert_eq!(names[3], "tcms-a_b");
        for n in &names {
            assert!(n.len() <= 24, "{n}");
        }
    }

    #[test]
    fn yaml_strings_are_escaped() {
        assert_eq!(yaml_str(r#"/a "b"\c"#), r#""/a \"b\"\\c""#);
        let parsed: String = serde_saphyr::from_str(&yaml_str("/用户/张 三/\"x\"")).unwrap();
        assert_eq!(parsed, "/用户/张 三/\"x\"");
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ip-local-gen-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
