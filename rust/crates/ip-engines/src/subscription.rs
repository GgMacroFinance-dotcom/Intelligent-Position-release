//! 用部署主人自己的订阅跑引擎（`docs/ip/m2-spec.md` D-64）。
//!
//! 只做三件事，都按官方规则来：
//! - 登录、查状态、登出只调官方 CLI 自己的命令（`claude auth …`、`codex login …`），终端直接交给它，
//!   ip 不转发、不记录、不读取任何凭据或令牌，也不接受粘贴进来的令牌。
//! - 凭据由 CLI 自己写在 `<data_dir>/subscriptions/<种类>` 里（权限 0700），跑引擎时把
//!   `CLAUDE_CONFIG_DIR` / `CODEX_HOME` 指向这里，不给 API key。
//! - 订阅只为它的主人工作：运行时按 [`ip_runtime::engine::Engine::owners`] 查发起人（见 `ip-runtime` 的 `agent.rs`）。

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// 引擎怎么登录。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    /// 用 `api_key_env` 里的 API key，按 API 价格计费。
    #[default]
    ApiKey,
    /// 用部署主人在主机上经 `ip subscription login` 登录的订阅（Claude Pro/Max、ChatGPT 套餐）。
    Subscription,
}

/// 用订阅时同时最多几个进程：订阅额度按“普通的个人使用”设计。
pub const MAX_SUBSCRIPTION_CONCURRENCY: usize = 2;

/// 同时最多几个进程：没写时用 API key 是 4，用订阅是 1。
pub(crate) fn concurrency(auth: AuthMode, configured: Option<usize>) -> usize {
    configured
        .unwrap_or(match auth {
            AuthMode::ApiKey => 4,
            AuthMode::Subscription => 1,
        })
        .max(1)
}

/// 登录方式和 `api_key_env`、`max_concurrency` 搭不搭。`key_required` 为真时用 API key 必须写 `api_key_env`。
pub(crate) fn validate(
    auth: AuthMode,
    api_key_env: Option<&str>,
    max_concurrency: Option<usize>,
    key_required: bool,
) -> Result<(), String> {
    match auth {
        AuthMode::ApiKey if key_required && api_key_env.is_none() => {
            Err("要写 api_key_env；想用部署主人的订阅就写 auth: subscription".into())
        }
        AuthMode::ApiKey => Ok(()),
        AuthMode::Subscription if api_key_env.is_some() => {
            Err("用订阅（auth: subscription）时不能写 api_key_env：同一个岗位只用一种登录方式".into())
        }
        AuthMode::Subscription if max_concurrency.is_some_and(|n| n > MAX_SUBSCRIPTION_CONCURRENCY) => Err(format!(
            "用订阅时 max_concurrency 最多 {MAX_SUBSCRIPTION_CONCURRENCY}：订阅额度按个人使用设计"
        )),
        AuthMode::Subscription => Ok(()),
    }
}

/// 引擎启动时拿到的登录方式。
#[derive(Clone, Debug)]
pub enum Auth {
    /// 从 `api_key_env` 读到的值；`None` 表示没配（Codex 允许不配）。
    ApiKey(Option<String>),
    Subscription(Subscription),
}

/// 一份订阅登录。
#[derive(Clone, Debug)]
pub struct Subscription {
    /// CLI 的配置目录，凭据由 CLI 自己写在里面。
    pub dir: PathBuf,
    /// 主人在外部渠道里的身份（`<渠道>:<用户 id>`）；控制台的人一律算主人。
    pub owners: Vec<String>,
}

/// 哪一种官方 CLI。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliKind {
    ClaudeCode,
    Codex,
    /// Google Antigravity 的 `agy`，经 ACP 调（D-65）。
    Antigravity,
}

impl CliKind {
    /// 目录名，也是 `ip subscription` 命令里的写法。
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }

    /// 告诉 CLI 配置目录在哪的环境变量。
    pub fn dir_env(self) -> &'static str {
        match self {
            Self::ClaudeCode => "CLAUDE_CONFIG_DIR",
            Self::Codex => "CODEX_HOME",
            // `agy` 没有配置目录的变量，设置和会话记录在 `~/.gemini/antigravity-cli` 下：换掉 HOME。
            Self::Antigravity => "HOME",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
        }
    }

    /// 默认的可执行文件。
    pub fn default_command(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "agy",
        }
    }
}

/// 对订阅登录做什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliAction {
    Login,
    Status,
    Logout,
}

/// 一种 CLI 的订阅目录：`<data_dir>/subscriptions/<种类>`。
pub fn dir(data_dir: &Path, kind: CliKind) -> PathBuf {
    data_dir.join("subscriptions").join(kind.name())
}

/// 只有要求命令审批的订阅岗位使用独立登录。与共享 CODEX_HOME 同级，
/// 不能把文件放在共享目录中，也不读取或链接 CLI 的登录凭据。
/// 岗位 id 可含路径分隔符；编码后只占一个路径分量，大小写不敏感的文件系统也不会串岗。
pub fn codex_approval_dir(shared: &Path, role: &str) -> PathBuf {
    use std::fmt::Write as _;
    let mut component = String::new();
    for byte in role.bytes() {
        write!(component, "{byte:02x}").expect("写入 String 不会失败");
    }
    shared.with_file_name("codex-approvals").join(component)
}

/// 建好订阅目录（只有主机用户自己能进）。Codex 的目录里写一份 `config.toml`，
/// 让它把凭据存成目录里的 `auth.json`：引擎进程的环境变量是清空的，连不上系统钥匙串。
pub fn prepare(dir: &Path, kind: CliKind) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    // Windows 上靠用户目录自带的 ACL（docs/ip/desktop.md 4.3）。
    #[cfg(windows)]
    std::fs::create_dir_all(dir)?;
    if kind == CliKind::Codex {
        let config = dir.join("config.toml");
        if !config.exists() {
            std::fs::write(&config, "cli_auth_credentials_store = \"file\"\n")?;
        }
    }
    Ok(())
}

/// 会挡住订阅登录的环境变量：有它们时 CLI 会改用 API key 或别的令牌。
const SHADOWING_ENV: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "ANTHROPIC_PROFILE",
    "CODEX_API_KEY",
    "OPENAI_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "GEMINI_API_KEY",
    "GOOGLE_GEMINI_BASE_URL",
    "AGY_ADC_AUTH",
];

/// 调官方 CLI 登录、查状态、登出的命令。保留终端的环境变量（登录要开浏览器、读终端），
/// 只换掉配置目录、去掉会挡住订阅的变量。标准输入输出由调用方交给终端。
pub fn cli_command(program: &str, kind: CliKind, dir: &Path, action: CliAction) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    for var in SHADOWING_ENV {
        cmd.env_remove(var);
    }
    cmd.env(kind.dir_env(), dir);
    match kind {
        CliKind::ClaudeCode => {
            cmd.args(match action {
                CliAction::Login => &["auth", "login", "--claudeai"][..],
                CliAction::Status => &["auth", "status", "--text"][..],
                CliAction::Logout => &["auth", "logout"][..],
            });
        }
        CliKind::Codex => {
            cmd.args(match action {
                // 设备码登录：主机上不用开浏览器，链接和一次性码显示在终端里，人在自己的浏览器里完成。
                CliAction::Login => &["login", "--device-auth"][..],
                CliAction::Status => &["login", "status"][..],
                CliAction::Logout => &["logout"][..],
            });
        }
        // `agy` 没有单独的登录、登出命令（官方文档）：登录和登出都打开交互式的 `agy`，
        // 第一次打开时它自己走登录（没浏览器时给链接、贴回授权码），登出在里面输入 `/logout`。
        // 查状态不走这里，见 [`crate::antigravity::probe_login`]。
        CliKind::Antigravity => {
            if action == CliAction::Status {
                cmd.arg("--version");
            }
        }
    }
    cmd
}

/// 用订阅时一轮失败，失败原因像是没登录、登录过期或额度用完时，附上该怎么办。
pub(crate) fn hint(kind: CliKind, error: String) -> String {
    hint_for_role(kind, error, None)
}

pub(crate) fn hint_for_role(kind: CliKind, error: String, role: Option<&str>) -> String {
    let lower = error.to_lowercase();
    let auth_like = [
        "login",
        "log in",
        "logged",
        "auth",
        "401",
        "403",
        "expired",
        "usage limit",
        "rate limit",
        "limit reached",
        "quota",
    ]
    .iter()
    .any(|k| lower.contains(k));
    if auth_like {
        let cli = match role {
            Some(id) => format!("{} --role {id}", kind.name()),
            None => kind.name().to_string(),
        };
        format!(
            "{error}\n（这个岗位用的是部署主人的 {} 订阅：可能是没登录、登录过期或额度用完。\
             在主机上运行 `ip subscription status {cli} --config <ip.yaml>` 查看，`ip subscription login {cli} --config <ip.yaml>` 重新登录。）",
            kind.label()
        )
    } else {
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_approval_homes_are_distinct_and_outside_the_shared_home() {
        let shared = dir(Path::new("data"), CliKind::Codex);
        let a = codex_approval_dir(&shared, "ops");
        assert!(!a.starts_with(&shared));
        assert_ne!(a, codex_approval_dir(&shared, "Ops"));
        assert_eq!(a.parent(), codex_approval_dir(&shared, "../运维/").parent());
        assert!(hint_for_role(CliKind::Codex, "401".into(), Some("ops")).contains("login codex --role ops"));
    }

    fn args(cmd: &std::process::Command) -> Vec<String> {
        cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn env(cmd: &std::process::Command, key: &str) -> Option<Option<String>> {
        cmd.get_envs()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
    }

    #[test]
    fn cli_commands_are_the_official_ones() {
        let dir = Path::new("/d/subscriptions/x");
        let claude = cli_command("claude", CliKind::ClaudeCode, dir, CliAction::Login);
        assert_eq!(args(&claude), ["auth", "login", "--claudeai"]);
        assert_eq!(
            env(&claude, "CLAUDE_CONFIG_DIR"),
            Some(Some("/d/subscriptions/x".into()))
        );
        // 有 API key 或令牌时 CLI 会改用它们：一律去掉。
        assert_eq!(env(&claude, "ANTHROPIC_API_KEY"), Some(None));
        assert_eq!(env(&claude, "CLAUDE_CODE_OAUTH_TOKEN"), Some(None));
        assert_eq!(
            args(&cli_command("claude", CliKind::ClaudeCode, dir, CliAction::Status)),
            ["auth", "status", "--text"]
        );
        assert_eq!(
            args(&cli_command("claude", CliKind::ClaudeCode, dir, CliAction::Logout)),
            ["auth", "logout"]
        );

        let codex = cli_command("codex", CliKind::Codex, dir, CliAction::Login);
        assert_eq!(args(&codex), ["login", "--device-auth"]);
        assert_eq!(env(&codex, "CODEX_HOME"), Some(Some("/d/subscriptions/x".into())));
        assert_eq!(env(&codex, "OPENAI_API_KEY"), Some(None));
        assert_eq!(
            args(&cli_command("codex", CliKind::Codex, dir, CliAction::Status)),
            ["login", "status"]
        );
        assert_eq!(
            args(&cli_command("codex", CliKind::Codex, dir, CliAction::Logout)),
            ["logout"]
        );
    }

    #[test]
    fn prepare_makes_a_private_dir() {
        let root = std::env::temp_dir().join(format!("ip-sub-{}", std::process::id()));
        let d = dir(&root, CliKind::Codex);
        prepare(&d, CliKind::Codex).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert_eq!(
            std::fs::read_to_string(d.join("config.toml")).unwrap(),
            "cli_auth_credentials_store = \"file\"\n"
        );
        // 再来一次不覆盖人改过的配置。
        std::fs::write(d.join("config.toml"), "# 改过\n").unwrap();
        prepare(&d, CliKind::Codex).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("config.toml")).unwrap(), "# 改过\n");
        let c = dir(&root, CliKind::ClaudeCode);
        prepare(&c, CliKind::ClaudeCode).unwrap();
        assert!(!c.join("config.toml").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn hint_only_for_login_or_limit_errors() {
        let h = hint(CliKind::ClaudeCode, "Not logged in · Please run /login".into());
        assert!(h.contains("ip subscription login claude-code"), "{h}");
        assert!(hint(CliKind::Codex, "You've hit your usage limit".into()).contains("ip subscription status codex"));
        assert_eq!(hint(CliKind::Codex, "进程退出码 2".into()), "进程退出码 2");
    }
}
