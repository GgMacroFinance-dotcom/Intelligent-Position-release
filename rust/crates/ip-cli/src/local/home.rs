//! 本机运行环境的目录（`docs/ip/local-runtime.md` 第 3 节）。
//!
//! ```text
//! <home>/                 默认 ~/.ip，可用 --home 或 IP_HOME 换
//!   local.json            端口、PostgreSQL 和 tcms 在哪（不含密钥）
//!   secrets.env           数据库密码、TCMS 令牌、模型的 key（只有本人可读写，0600）
//!   ip.yaml               组织配置，从示例配置生成，之后归用户改
//!   pg/data/              PostgreSQL 的数据目录
//!   run/                  PostgreSQL 的 Unix 套接字
//!   context/              团队上下文仓库（git）
//!   data/                 员工工作目录等（ip.yaml 的 data_dir）
//!   logs/                 macOS 后台服务的日志
//! ```

use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// `local.json` 的格式版本，改了字段含义时加一。
pub const STATE_VERSION: u32 = 1;

pub struct Home {
    pub root: PathBuf,
}

impl Home {
    /// `--home`，没给时 `IP_HOME`，再没有时 `~/.ip`。
    pub fn resolve(arg: Option<PathBuf>) -> Result<Self> {
        let root = match arg.or_else(|| std::env::var_os("IP_HOME").map(PathBuf::from)) {
            Some(p) => p,
            None => match std::env::var_os("HOME") {
                Some(h) => PathBuf::from(h).join(".ip"),
                None => bail!("没有 HOME 环境变量，请用 --home 指定本机运行环境放在哪"),
            },
        };
        let root = if root.is_relative() {
            std::env::current_dir()?.join(root)
        } else {
            root
        };
        Ok(Self { root })
    }

    pub fn state_path(&self) -> PathBuf {
        self.root.join("local.json")
    }
    pub fn secrets_path(&self) -> PathBuf {
        self.root.join("secrets.env")
    }
    pub fn config_path(&self) -> PathBuf {
        self.root.join("ip.yaml")
    }
    pub fn pg_data(&self) -> PathBuf {
        self.root.join("pg").join("data")
    }
    pub fn socket_dir(&self) -> PathBuf {
        self.root.join("run")
    }
    pub fn context_repo(&self) -> PathBuf {
        self.root.join("context")
    }
    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// 读 `local.json`；没初始化过时提示先 `ip local init`。
    pub fn state(&self) -> Result<State> {
        let path = self.state_path();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                bail!("{} 还不是本机运行环境，先运行 ip local init", self.root.display())
            }
            Err(e) => return Err(e).with_context(|| format!("读 {}", path.display())),
        };
        let state: State = serde_json::from_str(&text).with_context(|| format!("解析 {}", path.display()))?;
        if state.version != STATE_VERSION {
            bail!(
                "{} 的格式版本是 {}，这个 ip 只认 {STATE_VERSION}；请换用对应版本的 ip",
                path.display(),
                state.version
            );
        }
        Ok(state)
    }

    pub fn save_state(&self, state: &State) -> Result<()> {
        let text = serde_json::to_string_pretty(state)?;
        write_atomic(&self.state_path(), text.as_bytes(), 0o644)
    }

    /// 读 `secrets.env`。文件不存在时是空的。
    pub fn secrets(&self) -> Result<Vec<(String, String)>> {
        let path = self.secrets_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => parse_env(&text).with_context(|| format!("解析 {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e).with_context(|| format!("读 {}", path.display())),
        }
    }

    /// 子进程（PostgreSQL、tcms、ip serve）的环境变量：本进程的环境加上 `secrets.env`。
    /// 两边都有的以本进程为准，和常见的 dotenv 一样：临时在终端里 export 的值能盖过文件。
    pub fn child_env(&self) -> Result<Vec<(String, String)>> {
        Ok(self
            .secrets()?
            .into_iter()
            .filter(|(k, _)| std::env::var_os(k).is_none_or(|v| v.is_empty()))
            .collect())
    }
}

/// `local.json`：本机运行环境的固定设置，不含密钥。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct State {
    pub version: u32,
    /// PostgreSQL 的 bin 目录（initdb、postgres、psql、pg_isready）。
    pub pg_bin: PathBuf,
    /// PostgreSQL 只监听 127.0.0.1 的这个端口。
    pub pg_port: u16,
    /// tcms 可执行文件。
    pub tcms: PathBuf,
    /// tcms serve 监听 127.0.0.1 的这个端口。
    pub tcms_port: u16,
    /// ip serve 的监听地址。
    pub ip_addr: SocketAddr,
}

impl State {
    pub fn pg_tool(&self, name: &str) -> PathBuf {
        self.pg_bin.join(name)
    }
}

/// 解析 `KEY=VALUE` 一行一个的文件；`#` 开头的行和空行跳过，值两边的空白去掉，不处理引号。
pub fn parse_env(text: &str) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            bail!("第 {} 行不是 KEY=VALUE", i + 1);
        };
        let k = k.trim();
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            bail!("第 {} 行的变量名 `{k}` 只能用字母、数字和下划线", i + 1);
        }
        out.push((k.to_string(), v.trim().to_string()));
    }
    Ok(out)
}

/// 先写临时文件再改名，中途断电也不会留下半个文件。`mode` 是 Unix 权限。
pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)
        .with_context(|| format!("写 {}", tmp.display()))?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path).with_context(|| format!("改名为 {}", path.display()))?;
    Ok(())
}

/// 64 位十六进制的随机串，用作数据库密码。来自系统的安全随机源（uuid v4 走 getrandom）。
pub fn random_secret() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// TCMS 令牌放在哪个环境变量：`TCMS_TOKEN_` 加岗位 id 的大写，`-` 换成 `_`。
pub fn tcms_token_env(role: &str) -> String {
    let mut s = String::from("TCMS_TOKEN_");
    for c in role.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_uppercase());
        } else {
            s.push('_');
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_file_round_trip() {
        let text = "# 注释\n\nIP_DATABASE_URL=postgres://a:b@127.0.0.1:1/ip\nexport GLM_API_KEY = abc.def \n";
        let got = parse_env(text).unwrap();
        assert_eq!(
            got,
            vec![
                ("IP_DATABASE_URL".into(), "postgres://a:b@127.0.0.1:1/ip".into()),
                ("GLM_API_KEY".into(), "abc.def".into()),
            ]
        );
        assert!(parse_env("没有等号\n").is_err());
        assert!(parse_env("A-B=1\n").is_err());
    }

    #[test]
    fn token_env_names() {
        assert_eq!(tcms_token_env("macro-researcher"), "TCMS_TOKEN_MACRO_RESEARCHER");
        assert_eq!(tcms_token_env("ops_tester2"), "TCMS_TOKEN_OPS_TESTER2");
    }

    #[test]
    fn secrets_are_long_and_distinct() {
        let a = random_secret();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, random_secret());
    }
}
