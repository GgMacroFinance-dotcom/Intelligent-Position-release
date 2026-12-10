//! `ip node`：多节点（docs/ip/multi-node.md，D-68）。总控上生成加入码、看节点表；节点上加入总控、退出。
//!
//! - `ip node invite`、`ip node list` 在总控上跑，直接读写数据库，和运行中的服务用同一个库。
//! - `ip node join` 在节点上跑：用加入码换节点令牌，在 ip.yaml 末尾加一段 `node:`，令牌写进密钥文件（或打印一次）。
//! - `ip node leave` 在节点上跑：去掉 ip.yaml 里的 `node:` 和密钥文件里的令牌。总控那边还要在“节点”页吊销。
//!
//! 改 ip.yaml 前先用 `Config::from_yaml` 校验改好的全文，再写临时文件、改名换上，保留原文件的权限。

use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::Subcommand;
use ip_server::node_wire::{NodeInfo, NodeState};

/// 节点令牌默认放在这个环境变量里。
const DEFAULT_TOKEN_ENV: &str = "IP_NODE_TOKEN";
/// `ip node join` 加的那段配置前面的注释，`ip node leave` 认它。
const BLOCK_COMMENT: &str = "# 多节点";

#[derive(Subcommand)]
pub enum NodeCommand {
    /// 在总控上生成一个加入码（10 分钟内有效、只能用一次），在节点主机上用 `ip node join` 加入。服务在运行时也能用。
    Invite {
        #[arg(long)]
        config: PathBuf,
        /// 加入后这个节点叫什么，比如“北京一号”。
        #[arg(long)]
        name: String,
        /// 标签，可以给多个，比如 --label region=北京 --label gpu。
        #[arg(long = "label")]
        labels: Vec<String>,
    },
    /// 在总控上列出加入过的节点。在线状态要在控制台“节点”页看。
    List {
        #[arg(long)]
        config: PathBuf,
    },
    /// 在节点主机上加入总控：用加入码换节点令牌，在 ip.yaml 末尾加一段 node:。重启服务后生效。
    Join {
        /// 总控的地址，比如 https://ip.example.com。
        hub_url: String,
        /// 总控上 `ip node invite` 或“节点”页给的加入码（ipj_ 开头）。
        code: String,
        /// 这台主机的组织配置文件。
        #[arg(long)]
        config: PathBuf,
        /// 密钥文件（一行一个 名字=值，比如 Docker 部署的 .env、本机运行环境的 ~/.ip/secrets.env）。
        /// 给了就把令牌写进去；不给就把令牌打印一次。
        #[arg(long)]
        secrets: Option<PathBuf>,
        /// 节点令牌放在哪个环境变量里。
        #[arg(long, default_value = DEFAULT_TOKEN_ENV)]
        token_env: String,
    },
    /// 在节点主机上退出总控：去掉 ip.yaml 里的 node: 和密钥文件里的令牌。重启服务后生效；总控上还要在“节点”页吊销它。
    Leave {
        #[arg(long)]
        config: PathBuf,
        /// 密钥文件；给了就去掉里面的令牌那一行。
        #[arg(long)]
        secrets: Option<PathBuf>,
        /// 令牌所在的环境变量；省略时用 ip.yaml 里 node.token_env 写的。
        #[arg(long)]
        token_env: Option<String>,
    },
}

pub async fn main(command: NodeCommand) -> anyhow::Result<()> {
    match command {
        NodeCommand::Invite { config, name, labels } => invite(&config, &name, labels).await,
        NodeCommand::List { config } => list(&config).await,
        NodeCommand::Join {
            hub_url,
            code,
            config,
            secrets,
            token_env,
        } => join(&hub_url, &code, &config, secrets.as_deref(), &token_env).await,
        NodeCommand::Leave {
            config,
            secrets,
            token_env,
        } => leave(&config, secrets.as_deref(), token_env.as_deref()),
    }
}

const NOT_HUB: &str = "这台主机没有打开总控：在 ip.yaml 里加上 hub:（见 docs/ip/multi-node.md）再运行";

async fn invite(path: &Path, name: &str, labels: Vec<String>) -> anyhow::Result<()> {
    let config = ip_server::Config::load(path)?;
    let Some(hub) = config.hub() else { bail!(NOT_HUB) };
    let store = crate::open_store(&config).await?;
    let now = ip_core::now_ms();
    let invite = ip_server::hub::create_invite(&store, name, labels, hub.public_url.as_deref(), now)
        .await
        .map_err(anyhow::Error::msg)?;
    let minutes = (invite.expires_ms - now + 59_999) / 60_000;
    println!(
        "加入码：{}（节点名「{}」，{minutes} 分钟内有效，只能用一次）",
        invite.code, invite.name
    );
    if !invite.labels.is_empty() {
        println!("标签：{}", invite.labels.join("、"));
    }
    match &invite.command {
        Some(command) => println!("在节点主机上运行：\n  {command} --config <ip.yaml>"),
        None => println!(
            "在节点主机上运行：ip node join <总控地址> {} --config <ip.yaml>\n（在 ip.yaml 的 hub.public_url 写上总控对外的地址，这里就能给出完整的命令）",
            invite.code
        ),
    }
    println!("加上 --secrets <密钥文件> 可以把节点令牌直接写进密钥文件。");
    Ok(())
}

async fn list(path: &Path) -> anyhow::Result<()> {
    let config = ip_server::Config::load(path)?;
    if config.hub().is_none() {
        bail!(NOT_HUB);
    }
    let store = crate::open_store(&config).await?;
    let nodes = ip_server::hub::list_stored(&store).await.map_err(anyhow::Error::msg)?;
    if nodes.is_empty() {
        println!("还没有节点加入。用 ip node invite 生成加入码。");
        return Ok(());
    }
    let now = ip_core::now_ms();
    for node in &nodes {
        println!("{}", node_line(node, now));
    }
    println!("\n这里读不到在线状态，要在控制台“节点”页看。");
    Ok(())
}

fn node_line(node: &NodeInfo, now: i64) -> String {
    let mut line = format!("{}  {}", node.id, node.name);
    if node.is_hub {
        line.push_str("（总控自己）");
    }
    if node.state == NodeState::Incompatible {
        line.push_str("  协议版本不同");
    }
    if !node.labels.is_empty() {
        line.push_str(&format!("  标签：{}", node.labels.join("、")));
    }
    if let Some(host) = &node.hostname {
        line.push_str(&format!("  主机 {host}"));
    }
    if let Some(version) = &node.version {
        line.push_str(&format!("  版本 {version}"));
    }
    if let Some(agents) = node.agents {
        line.push_str(&format!("  {agents} 个员工"));
    }
    line.push_str(&format!(
        "  加入于{}  最后连着是{}",
        ago(now, node.joined_at_ms),
        ago(now, node.last_seen_ms)
    ));
    line
}

/// “3 分钟前”这样的说法。
fn ago(now: i64, then: i64) -> String {
    let secs = (now - then).max(0) / 1000;
    match secs {
        0..60 => "刚才".into(),
        60..3600 => format!(" {} 分钟前", secs / 60),
        3600..86_400 => format!(" {} 小时前", secs / 3600),
        _ => format!(" {} 天前", secs / 86_400),
    }
}

async fn join(hub_url: &str, code: &str, path: &Path, secrets: Option<&Path>, token_env: &str) -> anyhow::Result<()> {
    check_env_name(token_env)?;
    let text = std::fs::read_to_string(path).with_context(|| format!("读不了 {}", path.display()))?;
    let config = ip_server::Config::load(path)?;
    can_join(&config, &text).map_err(anyhow::Error::msg)?;
    let base = ip_server::node_wire::base_url(hub_url).map_err(anyhow::Error::msg)?;
    // 先用占位的名字校验一遍改好的配置，免得加入码用掉了配置却写不进去。
    validated(&append_node_block(&text, &base, token_env, "?", "?"), &base)?;
    if let Some(file) = secrets
        && let Some(dir) = file.parent().filter(|d| !d.as_os_str().is_empty())
        && !dir.is_dir()
    {
        bail!("密钥文件的目录 {} 不存在", dir.display());
    }

    let joined = ip_server::node_link::join(&base, code, ip_server::node_link::hostname().await)
        .await
        .map_err(anyhow::Error::msg)?;
    if !joined
        .token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        bail!("总控给的节点令牌格式不对");
    }
    let line = format!("{token_env}={}", joined.token);

    match secrets {
        Some(file) => {
            if let Err(e) = write_secret(file, token_env, &joined.token) {
                // 令牌只给这一次：写不进去就打印出来，免得白用一个加入码。
                println!("{line}");
                return Err(e.context(format!(
                    "令牌没能写进 {}；上面那一行就是令牌，请自己写进密钥文件",
                    file.display()
                )));
            }
            println!("节点令牌已写进 {}（{token_env}）", file.display());
        }
        None => {
            println!("节点令牌（只显示这一次）：\n\n{line}\n");
            println!(
                "把上面这一行写进密钥文件：Docker 部署写进 .env；本机运行环境写进 ~/.ip/secrets.env。不要写进 ip.yaml。"
            );
        }
    }

    let new_text = append_node_block(&text, &base, token_env, &joined.hub_name, &joined.name);
    validated(&new_text, &base)?;
    if let Err(e) = write_atomic(path, &new_text) {
        // 加入码已经用掉了：写不进去（比如 Docker 部署里 ip.yaml 是只读挂载的）就把这一段打印出来，让人自己加。
        let block = new_text.strip_prefix(text.as_str()).unwrap_or(&new_text);
        println!(
            "{} 写不进去（{e:#}）。已加入总控「{}」，在总控上叫「{}」；把下面这一段加到 ip.yaml 末尾\
             （Docker 部署改主机上那份）：\n{block}",
            path.display(),
            joined.hub_name,
            joined.name,
        );
        println!("重启服务后生效");
        return Ok(());
    }
    println!(
        "已加入总控「{}」，在总控上叫「{}」；{} 里加了 node: 一段。",
        joined.hub_name,
        joined.name,
        path.display()
    );
    println!("重启服务后生效");
    Ok(())
}

fn leave(path: &Path, secrets: Option<&Path>, token_env: Option<&str>) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(path).with_context(|| format!("读不了 {}", path.display()))?;
    let config = ip_server::Config::from_yaml(&text)?;
    let token_env = token_env
        .map(String::from)
        .or_else(|| config.node.as_ref().map(|n| n.token_env.clone()))
        .unwrap_or_else(|| DEFAULT_TOKEN_ENV.into());
    check_env_name(&token_env)?;
    match remove_node_block(&text) {
        Some(new_text) => {
            let parsed = ip_server::Config::from_yaml(&new_text)
                .map_err(|e| anyhow::anyhow!("去掉 node: 以后配置不对了（{e}），没有改 {}", path.display()))?;
            if parsed.node.is_some() {
                bail!("{} 里的 node: 不是顶格写的一段，请手动去掉", path.display());
            }
            write_atomic(path, &new_text).with_context(|| format!("写不了 {}", path.display()))?;
            println!("已从 {} 去掉 node: 一段。", path.display());
        }
        None if config.node.is_some() => bail!("{} 里的 node: 不是顶格写的一段，请手动去掉", path.display()),
        None => println!("{} 里没有 node:，不用改。", path.display()),
    }
    if let Some(file) = secrets {
        match std::fs::read_to_string(file) {
            Ok(env) => match remove_env_line(&env, &token_env) {
                Some(new_env) => {
                    write_atomic(file, &new_env).with_context(|| format!("写不了 {}", file.display()))?;
                    println!("已从 {} 去掉 {token_env}。", file.display());
                }
                None => println!("{} 里没有 {token_env}。", file.display()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!("{} 不存在，不用改。", file.display()),
            Err(e) => return Err(anyhow::Error::new(e).context(format!("读不了 {}", file.display()))),
        }
    }
    println!("重启服务后生效。总控那边还要有管理员在控制台“节点”页吊销这个节点，令牌才真正作废。");
    Ok(())
}

/// 已经是节点或者打开了总控的主机不能再加入（不做级联）。
fn can_join(config: &ip_server::Config, text: &str) -> Result<(), String> {
    if config.node.is_some() || top_level_key(text, "node").is_some() {
        return Err("这台主机已经是节点（ip.yaml 里有 node:）；要换总控，先运行 ip node leave".into());
    }
    if config.hub().is_some() {
        return Err("这台主机打开了总控（ip.yaml 里有 hub:），不能再作为节点加入别的总控（不做级联）".into());
    }
    Ok(())
}

/// 改好的配置要能解析、`node.hub_url` 要和给的一样。
fn validated(text: &str, base: &str) -> anyhow::Result<()> {
    let config = ip_server::Config::from_yaml(text).map_err(|e| anyhow::anyhow!("加上 node: 以后配置不对：{e}"))?;
    match &config.node {
        Some(node) if node.hub_url == base => Ok(()),
        _ => bail!("加上 node: 以后读出来的总控地址不对，没有改配置"),
    }
}

fn check_env_name(name: &str) -> anyhow::Result<()> {
    let ok = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok {
        bail!("环境变量名 {name} 不对：只能用字母、数字和下划线，不能以数字开头");
    }
    Ok(())
}

/// 名字里不让换行之类的字符混进注释。
fn one_line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// 在配置末尾加一段 `node:`。
fn append_node_block(text: &str, base: &str, token_env: &str, hub_name: &str, name: &str) -> String {
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!(
        "\n{BLOCK_COMMENT}（docs/ip/multi-node.md）：这台主机作为节点连到总控「{}」，在总控上叫「{}」。\nnode:\n  hub_url: {base}\n  token_env: {token_env}\n",
        one_line(hub_name),
        one_line(name)
    ));
    out
}

/// 顶格写的 `key:` 在第几行。
fn top_level_key(text: &str, key: &str) -> Option<usize> {
    text.lines().position(|line| {
        line.strip_prefix(key)
            .and_then(|rest| rest.strip_prefix(':'))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', '#', '\r']))
    })
}

/// 去掉顶格的 `node:` 一段：这一行和下面缩进的行，前面紧挨着的 `# 多节点` 注释和再前面的一个空行。
/// 没有这一段时返回 `None`。
fn remove_node_block(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let start = top_level_key(text, "node")?;
    let blank = |l: &str| l.trim().is_empty();
    let mut end = start + 1;
    while end < lines.len() && (lines[end].starts_with([' ', '\t']) || blank(lines[end])) {
        end += 1;
    }
    // 段后的空行留着，是下一段前面的。
    while end > start + 1 && blank(lines[end - 1]) {
        end -= 1;
    }
    let mut from = start;
    if from > 0 && lines[from - 1].starts_with(BLOCK_COMMENT) {
        from -= 1;
    }
    if from > 0 && blank(lines[from - 1]) {
        from -= 1;
    }
    let mut out: String = lines[..from].concat();
    out.push_str(&lines[end..].concat());
    Some(out)
}

/// `KEY=` 开头（也认 `export KEY=`）的行。
fn is_env_line(line: &str, key: &str) -> bool {
    let line = line.trim_start();
    let line = line.strip_prefix("export ").map_or(line, str::trim_start);
    line.strip_prefix(key).is_some_and(|rest| rest.starts_with('='))
}

/// 设置 `KEY=value`：有就换掉第一行、去掉重复的，没有就加在最后。其他行不动。
fn set_env_line(text: &str, key: &str, value: &str) -> String {
    let mut out = String::new();
    let mut done = false;
    for line in text.split_inclusive('\n') {
        if is_env_line(line, key) {
            if !done {
                out.push_str(&format!("{key}={value}\n"));
                done = true;
            }
        } else {
            out.push_str(line);
        }
    }
    if !done {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("{key}={value}\n"));
    }
    out
}

/// 去掉 `KEY=` 的行；没有时返回 `None`。
fn remove_env_line(text: &str, key: &str) -> Option<String> {
    let kept: Vec<&str> = text
        .split_inclusive('\n')
        .filter(|line| !is_env_line(line, key))
        .collect();
    (kept.len() != text.split_inclusive('\n').count()).then(|| kept.concat())
}

/// 把令牌写进密钥文件：没有就新建（只有自己能读写）；别人能读的改成只有自己能读写。
fn write_secret(file: &Path, key: &str, token: &str) -> anyhow::Result<()> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            let mode = std::fs::metadata(file)?.permissions().mode();
            if mode & 0o077 != 0 {
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))?;
                println!(
                    "{} 原来别人也能读（权限 {:o}），已改成只有自己能读写（600）。",
                    file.display(),
                    mode & 0o777
                );
            }
            write_atomic(file, &set_env_line(&text, key, token))?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(file)?;
            f.write_all(set_env_line("", key, token).as_bytes())?;
            f.sync_all()?;
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// 先写同目录下的临时文件（权限和原文件一样），再改名换上，写到一半断电也不会留下半个文件。
fn write_atomic(path: &Path, text: &str) -> anyhow::Result<()> {
    let permissions = std::fs::metadata(path)?.permissions();
    let name = path.file_name().context("不是文件")?.to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.ip-tmp-{}", std::process::id()));
    let written = (|| -> anyhow::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.set_permissions(permissions)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"endpoints:
  glm: { base_url: "https://glm.example" }
roles:
  - { id: ops, description: 运维, model: { default: glm/m } }
agents:
  - { id: ops-1, role: ops, name: 小维 }
"#;

    #[test]
    fn appends_and_removes_the_node_block() {
        let joined = append_node_block(BASE, "https://hub.example.com", "IP_NODE_TOKEN", "总部", "北京\n一号");
        assert!(joined.starts_with(BASE));
        assert!(
            joined.ends_with(
                "\n\n# 多节点（docs/ip/multi-node.md）：这台主机作为节点连到总控「总部」，在总控上叫「北京 一号」。\nnode:\n  hub_url: https://hub.example.com\n  token_env: IP_NODE_TOKEN\n"
            ),
            "{joined}"
        );
        validated(&joined, "https://hub.example.com").unwrap();
        let config = ip_server::Config::from_yaml(&joined).unwrap();
        assert_eq!(config.node.unwrap().token_env, "IP_NODE_TOKEN");
        // 来回一趟原样回来。
        assert_eq!(remove_node_block(&joined).unwrap(), BASE);
        // 没有结尾换行的也行。
        let bare = BASE.trim_end();
        assert_eq!(
            remove_node_block(&append_node_block(bare, "https://h", "T", "a", "b")).unwrap(),
            format!("{bare}\n")
        );
        assert_eq!(remove_node_block(BASE), None);
    }

    #[test]
    fn removes_a_hand_written_node_block_in_the_middle() {
        let text = "a: 1\n\nnode:\n  hub_url: https://h\n\n  # 注释\n  token_env: T\n\nb: 2\n";
        assert_eq!(remove_node_block(text).unwrap(), "a: 1\n\nb: 2\n");
        let flow = "a: 1\nnode: { hub_url: https://h, token_env: T }\nb: 2\n";
        assert_eq!(remove_node_block(flow).unwrap(), "a: 1\nb: 2\n");
        // `nodes:`、缩进的 `node:` 不算。
        assert_eq!(remove_node_block("nodes: 1\nx:\n  node: 2\n"), None);
    }

    #[test]
    fn sets_and_removes_env_lines() {
        let env = "# 密钥\nIP_TOKEN=abc\nIP_NODE_TOKEN=old\nexport IP_NODE_TOKEN=dup\nOTHER=1";
        let set = set_env_line(env, "IP_NODE_TOKEN", "ipn_new");
        assert_eq!(set, "# 密钥\nIP_TOKEN=abc\nIP_NODE_TOKEN=ipn_new\nOTHER=1");
        assert_eq!(
            set_env_line("A=1", "IP_NODE_TOKEN", "ipn_x"),
            "A=1\nIP_NODE_TOKEN=ipn_x\n"
        );
        assert_eq!(set_env_line("", "K", "v"), "K=v\n");
        // 名字是前缀的不算。
        assert_eq!(remove_env_line("IP_NODE_TOKEN_OLD=1\n", "IP_NODE_TOKEN"), None);
        assert_eq!(
            remove_env_line(env, "IP_NODE_TOKEN").unwrap(),
            "# 密钥\nIP_TOKEN=abc\nOTHER=1"
        );
    }

    #[test]
    fn refuses_to_join_twice_or_from_a_hub() {
        let fresh = ip_server::Config::from_yaml(BASE).unwrap();
        can_join(&fresh, BASE).unwrap();
        let node = format!("{BASE}node: {{ hub_url: \"https://hub.example.com\", token_env: IP_NODE_TOKEN }}\n");
        let err = can_join(&ip_server::Config::from_yaml(&node).unwrap(), &node).unwrap_err();
        assert!(err.contains("ip node leave"), "{err}");
        let hub = format!("{BASE}hub: {{ name: 总部 }}\n");
        let err = can_join(&ip_server::Config::from_yaml(&hub).unwrap(), &hub).unwrap_err();
        assert!(err.contains("总控"), "{err}");
        // 关着的总控不挡。
        let off = format!("{BASE}hub: {{ enabled: false }}\n");
        can_join(&ip_server::Config::from_yaml(&off).unwrap(), &off).unwrap();
        assert!(check_env_name("IP_NODE_TOKEN").is_ok());
        assert!(check_env_name("1X").is_err() && check_env_name("A=B").is_err() && check_env_name("").is_err());
    }

    #[test]
    fn writes_secrets_privately_and_atomically() {
        let dir = std::env::temp_dir().join(format!("ip-node-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("secrets.env");
        write_secret(&file, "IP_NODE_TOKEN", "ipn_a").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "IP_NODE_TOKEN=ipn_a\n");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        // 别人能读的改成 600；其他行不动。
        std::fs::write(&file, "A=1\nIP_NODE_TOKEN=ipn_a\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_secret(&file, "IP_NODE_TOKEN", "ipn_b").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "A=1\nIP_NODE_TOKEN=ipn_b\n");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        // 改 ip.yaml 保留原来的权限。
        let yaml = dir.join("ip.yaml");
        std::fs::write(&yaml, BASE).unwrap();
        std::fs::set_permissions(&yaml, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic(&yaml, "x: 1\n").unwrap();
        assert_eq!(std::fs::read_to_string(&yaml).unwrap(), "x: 1\n");
        assert_eq!(std::fs::metadata(&yaml).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "不留临时文件");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn says_how_long_ago() {
        assert_eq!(ago(120_000, 100_000), "刚才");
        assert_eq!(ago(3 * 60_000, 0), " 3 分钟前");
        assert_eq!(ago(2 * 86_400_000, 0), " 2 天前");
    }
}
