//! `ip check`：逐项检查 `ip.yaml` 里配的东西能不能用。真实验收（`docs/ip/m2-acceptance.md`）的第一步。
//!
//! 只做读和最轻的调用：列端点的模型、调 Slack 的 `auth.test` 和 `apps.connections.open`（不连 WebSocket）、
//! 跑 `codex --version`、读数据源目录、连一下 MCP 服务器再断开。不发消息，不调模型，不花钱。

use std::fmt::Write as _;
use std::time::Duration;

use crate::config::{ChannelConfig, Config, SandboxMode};

const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// 能用，但有要注意的地方。
    Warn,
    Fail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub status: Status,
    /// 检查的是什么，比如“端点 deepseek”。
    pub item: String,
    pub detail: String,
}

#[derive(Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
}

impl Report {
    fn push(&mut self, status: Status, item: impl Into<String>, detail: impl Into<String>) {
        self.findings.push(Finding {
            status,
            item: item.into(),
            detail: detail.into(),
        });
    }

    pub fn failed(&self) -> bool {
        self.findings.iter().any(|f| f.status == Status::Fail)
    }

    /// 给人看的结果：每项一行，最后一行是汇总。
    pub fn render(&self) -> String {
        let mut out = String::new();
        for f in &self.findings {
            let mark = match f.status {
                Status::Ok => "✓",
                Status::Warn => "!",
                Status::Fail => "✗",
            };
            let _ = writeln!(out, "{mark} {}：{}", f.item, f.detail);
        }
        let count = |s| self.findings.iter().filter(|f| f.status == s).count();
        let _ = writeln!(
            out,
            "\n{} 项通过，{} 项要注意，{} 项失败",
            count(Status::Ok),
            count(Status::Warn),
            count(Status::Fail)
        );
        out
    }
}

/// 跑全部检查。`env` 读环境变量（测试里可以换掉）。
pub async fn check(config: &Config, env: &(dyn Fn(&str) -> Option<String> + Sync)) -> Report {
    let mut r = Report::default();
    let present = |var: &str| env(var).filter(|v| !v.is_empty());

    if let Some(var) = &config.auth_token_env {
        match present(var) {
            Some(_) => r.push(Status::Ok, "访问令牌", format!("{var} 已设置")),
            None => r.push(Status::Fail, "访问令牌", format!("环境变量 {var} 没有设置")),
        }
    }

    check_data_dir(config, &mut r);
    check_database(config, &present, &mut r).await;
    check_sandbox(config, &mut r).await;
    let jail = check_engine_jail(config, &mut r).await;

    let http = reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
        .unwrap_or_default();
    for (name, ep) in &config.endpoints {
        check_endpoint(config, name, ep, &http, &present, &mut r).await;
    }

    if !config.data_sources.is_empty() {
        match ip_data::DataHub::open(&config.data_sources, std::path::Path::new(".")) {
            Ok(hub) => {
                for h in hub.health() {
                    let item = format!("数据源 {}", h.name);
                    match (&h.error, h.readable, h.series) {
                        (Some(e), ..) => r.push(Status::Fail, item, e.clone()),
                        (None, _, 0) => r.push(Status::Warn, item, "目录里没有登记任何序列"),
                        (None, 0, n) => {
                            r.push(Status::Warn, item, format!("{n} 个序列都还没有数据，先跑 ip data pull"))
                        }
                        (None, k, n) if k < n => r.push(Status::Warn, item, format!("{n} 个序列里 {k} 个有数据")),
                        (None, _, n) => r.push(Status::Ok, item, format!("{n} 个序列都有数据")),
                    }
                }
            }
            Err(e) => r.push(Status::Fail, "数据源", e.to_string()),
        }
    }

    if !config.mcp_servers.is_empty() {
        match ip_mcp::McpHub::connect_with_env(&config.mcp_servers, env).await {
            Ok(hub) => {
                // 连不上的服务器不挡住服务启动，但这里照样算失败，提醒先修好。
                for down in hub.unavailable() {
                    let roles = if down.roles.is_empty() {
                        "所有岗位".to_string()
                    } else {
                        down.roles.iter().map(|r| r.as_str()).collect::<Vec<_>>().join("、")
                    };
                    let after = if down.error.retryable() {
                        format!(
                            "服务仍会启动，并在后台重连 {} 次；连上之前 {roles} 用不了它的工具",
                            ip_mcp::Reconnect::default().attempts
                        )
                    } else {
                        format!("服务仍会启动，{roles} 用不了它的工具；密钥没设不会重连，设好后重启服务")
                    };
                    r.push(
                        Status::Fail,
                        format!("MCP 服务器 {}", down.name),
                        format!("{}；{after}", down.error),
                    );
                }
                let connected = config.mcp_servers.len() - hub.unavailable().len();
                if connected > 0 {
                    let tools: usize = config
                        .roles
                        .iter()
                        .map(|role| hub.specs_for(&role.id).len())
                        .max()
                        .unwrap_or_default();
                    let detail = if hub.unavailable().is_empty() {
                        format!("{connected} 个都连上了，共 {tools} 个工具")
                    } else {
                        format!("{connected} 个连上了，共 {tools} 个工具")
                    };
                    r.push(Status::Ok, "MCP 服务器", detail);
                }
                check_team_context(config, &hub, &mut r).await;
                hub.shutdown().await;
            }
            Err(e) => r.push(Status::Fail, "MCP 服务器", e.to_string()),
        }
    }

    for (role, engine) in &config.engines {
        check_engine(role, engine, config, &jail, &present, &mut r).await;
    }

    for (name, channel) in &config.channels {
        let ChannelConfig::Slack(slack) = channel;
        let item = format!("渠道 {name}");
        let missing: Vec<&str> = [slack.bot_token_env.as_str(), slack.app_token_env.as_str()]
            .into_iter()
            .filter(|v| present(v).is_none())
            .collect();
        if !missing.is_empty() {
            r.push(Status::Fail, item, format!("环境变量 {} 没有设置", missing.join("、")));
            continue;
        }
        let env = |var: &str| present(var).ok_or_else(|| anyhow::anyhow!("环境变量 {var} 没有设置"));
        match crate::app::slack_channel(name, slack, env) {
            Ok((channel, _)) => match channel.verify().await {
                Ok(detail) => r.push(Status::Ok, item, detail),
                Err(e) => r.push(Status::Fail, item, e),
            },
            Err(e) => r.push(Status::Fail, item, e.to_string()),
        }
    }

    if let Some(node) = &config.node {
        check_node(node, &http, &present, &mut r).await;
    }
    r
}

/// 节点（D-68）：令牌在不在，用它问一下总控（`GET /node/check`）令牌还有效没有、协议版本对不对。不连 `/node`，
/// 不影响正连着的节点。
async fn check_node(
    node: &crate::config::NodeConfig,
    http: &reqwest::Client,
    present: &(dyn Fn(&str) -> Option<String> + Sync),
    r: &mut Report,
) {
    const ITEM: &str = "总控";
    let var = &node.token_env;
    let Some(token) = present(var) else {
        r.push(
            Status::Fail,
            ITEM,
            format!("环境变量 {var} 没有设置：节点令牌在 ip node join 时给出，写进密钥文件后重启服务"),
        );
        return;
    };
    let base = match crate::node_wire::base_url(&node.hub_url) {
        Ok(base) => base,
        Err(e) => {
            r.push(Status::Fail, ITEM, e);
            return;
        }
    };
    let url = format!("{base}/node/check");
    let resp = match http.get(&url).bearer_auth(token).send().await {
        Ok(resp) => resp,
        Err(e) => {
            r.push(Status::Fail, ITEM, format!("连不上 {url}：{e}"));
            return;
        }
    };
    match resp.status().as_u16() {
        200 => match resp.json::<crate::node_wire::NodeCheck>().await {
            Ok(c) if c.protocol != crate::node_wire::NODE_PROTOCOL => r.push(
                Status::Fail,
                ITEM,
                format!(
                    "总控「{}」的节点协议版本是 {}，这台节点是 {}，总控不会转发请求：把版本旧的一边（ip 程序）升级到一样新",
                    c.hub_name,
                    c.protocol,
                    crate::node_wire::NODE_PROTOCOL
                ),
            ),
            Ok(c) => r.push(
                Status::Ok,
                ITEM,
                format!("已连上总控「{}」，节点名「{}」", c.hub_name, c.name),
            ),
            Err(e) => r.push(
                Status::Fail,
                ITEM,
                format!("{url} 的回复看不懂（{e}）；总控的 ip 程序可能太旧，升级总控"),
            ),
        },
        401 => r.push(
            Status::Fail,
            ITEM,
            "节点令牌无效或已被吊销：在总控上重新生成加入码，再在这台主机上运行 ip node leave、ip node join",
        ),
        status @ (404 | 405) => r.push(
            Status::Fail,
            ITEM,
            format!("{url} 回 HTTP {status}：总控没有打开 hub:，或者 node.hub_url 写错了"),
        ),
        status => r.push(Status::Fail, ITEM, format!("{url} 回 HTTP {status}")),
    }
}

/// 接了团队上下文的岗位：用这个岗位的令牌取一次包，看令牌和岗位名对不对得上。
async fn check_team_context(config: &Config, hub: &ip_mcp::McpHub, r: &mut Report) {
    for (role, team) in &config.team_context.roles {
        let item = format!("团队上下文 {role}");
        // 服务器没连上的，上面已经报过了。
        if hub.unavailable().iter().any(|u| u.name == team.server) {
            continue;
        }
        let mut args = serde_json::Map::new();
        args.insert(
            "role".into(),
            team.role.clone().unwrap_or_else(|| role.to_string()).into(),
        );
        if let Some(t) = &team.team {
            args.insert("team".into(), t.clone().into());
        }
        args.insert("task".into(), "ip check：试取一次上下文包".into());
        args.insert("budget_tokens".into(), config.team_context.budget_tokens.into());
        let wait = std::time::Duration::from_secs(10);
        match hub.call_json(&team.server, "context_get", args, wait).await {
            Ok(pack) => {
                let tokens = |k: &str| pack.get(k).and_then(|v| v.as_u64()).unwrap_or_default();
                r.push(
                    Status::Ok,
                    item,
                    format!(
                        "经 {} 取到了包：固定前缀约 {} token，按任务挑的约 {} token",
                        team.server,
                        tokens("prefix_tokens"),
                        tokens("task_tokens")
                    ),
                );
            }
            Err(e) => r.push(Status::Fail, item, format!("经 {} 取包失败：{e}", team.server)),
        }
    }
}

/// 工具沙箱能不能用，每条命令的资源上限是否生效：在沙箱里读一次实际的 rlimit 和 `/tmp` 大小，和配置的比。
async fn check_sandbox(config: &Config, r: &mut Report) {
    match config.sandbox.mode {
        SandboxMode::None => {
            r.push(
                Status::Warn,
                "工具沙箱",
                crate::sandbox_setup::no_sandbox_warning(config),
            );
            return;
        }
        SandboxMode::Seatbelt => {
            match crate::sandbox_setup::tool_sandbox(config).await {
                Ok(sb) => {
                    r.push(
                        Status::Ok,
                        "工具沙箱",
                        "sandbox-exec 可用：只能写工作目录，读不到用户目录和数据目录",
                    );
                    for missing in sb.missing_limits() {
                        r.push(Status::Warn, "命令资源上限", missing.clone());
                    }
                }
                Err(e) => r.push(Status::Fail, "工具沙箱", e.to_string()),
            }
            return;
        }
        SandboxMode::Bubblewrap => {}
    }
    let wanted = config.sandbox.limits.resolve();
    let sandbox = match ip_tools::Sandbox::bubblewrap(config.sandbox.network, &wanted).await {
        Ok(s) => s,
        Err(e) => {
            r.push(
                Status::Fail,
                "工具沙箱",
                format!("{e}。{}", crate::sandbox_setup::SANDBOX_HELP),
            );
            return;
        }
    };
    r.push(Status::Ok, "工具沙箱", "bubblewrap 可用");
    for missing in sandbox.missing_limits() {
        r.push(Status::Warn, "命令资源上限", missing.clone());
    }
    match sandbox.observe_limits().await {
        Ok(observed) => {
            let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok();
            // 真实用户 id，`/proc/self/status` 的 `Uid:` 第一列。读不到时按不是 root 算。
            let root = std::fs::read_to_string("/proc/self/status").is_ok_and(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("Uid:"))
                    .and_then(|v| v.split_whitespace().next())
                    == Some("0")
            });
            for (status, detail) in limit_findings(&sandbox.limits(), &observed, kernel.as_deref(), root) {
                r.push(status, "命令资源上限", detail);
            }
        }
        Err(e) => r.push(Status::Fail, "命令资源上限", format!("在沙箱里读取实际上限失败：{e}")),
    }
}

/// 比较要加的上限（`applied`，已去掉这台机器加不上的项）和沙箱里实际读到的（`observed`）。
/// `kernel` 是 `/proc/sys/kernel/osrelease` 的内容，`root` 表示服务以 root 运行。
fn limit_findings(
    applied: &ip_tools::CommandLimits,
    observed: &ip_tools::CommandLimits,
    kernel: Option<&str>,
    root: bool,
) -> Vec<(Status, String)> {
    let mut out = Vec::new();
    if !applied.satisfied_by(observed) {
        let show = |l: &ip_tools::CommandLimits| l.describe().unwrap_or_else(|| "全都不限".into());
        out.push((
            Status::Fail,
            format!("没有生效：要求{}，沙箱里实际是{}", show(applied), show(observed)),
        ));
        return out;
    }
    match applied.describe() {
        Some(text) => out.push((Status::Ok, format!("已生效：{text}"))),
        None => out.push((
            Status::Warn,
            "全都不限：一条命令能用光整个容器或主机的进程数和内存".into(),
        )),
    }
    if applied.processes.is_some() {
        if root {
            out.push((
                Status::Warn,
                "服务以 root 运行，进程数上限对 root 不起作用；换成普通用户运行（Docker 镜像默认是 ip 用户）".into(),
            ));
        }
        let version = kernel.and_then(|k| {
            let mut it = k.trim().split(['.', '-']).map(|p| p.parse::<u32>().ok());
            Some((it.next()??, it.next()??))
        });
        if let Some((major, minor)) = version
            && (major, minor) < (5, 14)
        {
            out.push((
                Status::Warn,
                format!(
                    "内核 {major}.{minor} 早于 5.14：进程数按这个用户在整台机器上的总数算，服务自己的线程、MCP 子进程、\
                     别的员工的命令都算在里面，员工的命令可能起不来；升级内核，或把 processes 调高"
                ),
            ));
        }
    }
    out
}

fn check_data_dir(config: &Config, r: &mut Report) {
    let dir = &config.data_dir;
    if let Err(e) = std::fs::create_dir_all(dir) {
        r.push(Status::Fail, "数据目录", format!("创建 {} 失败：{e}", dir.display()));
        return;
    }
    let probe = dir.join(".ip-check");
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
        }
        Err(e) => {
            r.push(Status::Fail, "数据目录", format!("{} 不可写：{e}", dir.display()));
            return;
        }
    }
    r.push(Status::Ok, "数据目录", format!("{} 可写", dir.display()));
}

/// 连得上 PostgreSQL、迁移能跑。会建 schema 和表（和第一次启动一样）。
async fn check_database(config: &Config, present: &(dyn Fn(&str) -> Option<String> + Sync), r: &mut Report) {
    let db = match config.database.resolve(&|var| present(var)) {
        Ok(db) => db,
        Err(e) => {
            r.push(Status::Fail, "数据库", e);
            return;
        }
    };
    match ip_store::Store::connect(&db).await {
        Ok(_) => r.push(Status::Ok, "数据库", format!("连上了，schema {}", db.schema)),
        Err(e) => r.push(Status::Fail, "数据库", format!("连不上：{e}")),
    }
}

async fn check_endpoint(
    config: &Config,
    name: &str,
    ep: &crate::config::EndpointConfig,
    http: &reqwest::Client,
    present: &(dyn Fn(&str) -> Option<String> + Sync),
    r: &mut Report,
) {
    let item = format!("端点 {name}");
    // 这个端点上岗位、语义分派和岗位记忆要用的模型（用外部引擎的岗位不调模型），去重后按名字排。
    let mut wanted: Vec<String> = config
        .roles
        .iter()
        .filter(|role| !config.engines.contains_key(role.id.as_str()))
        .flat_map(|role| std::iter::once(&role.model.default).chain(role.model.escalate.as_ref()))
        .chain(config.router.semantic.as_ref().map(|s| &s.model))
        .chain(config.memory.extract_model.as_ref())
        .chain(config.memory.consolidation_model.as_ref())
        .filter_map(|m| m.split_once('/'))
        .filter(|(ep_name, _)| *ep_name == name)
        .map(|(_, model)| model.to_string())
        .collect();
    wanted.sort();
    wanted.dedup();
    let key = match &ep.api_key_env {
        Some(var) => match present(var) {
            Some(k) => Some(k),
            // 示例配置里留着备用的端点（比如换回 OpenAI 用的），没人用时缺 key 不算失败。
            None if wanted.is_empty() => {
                r.push(
                    Status::Warn,
                    item,
                    format!("没有岗位用这个端点，环境变量 {var} 也没设置，先不查"),
                );
                return;
            }
            None => {
                r.push(Status::Fail, item, format!("环境变量 {var} 没有设置"));
                return;
            }
        },
        None => None,
    };
    let url = format!("{}/models", ep.base_url.trim_end_matches('/'));
    let mut req = http.get(&url);
    if let Some(k) = &key {
        req = req.bearer_auth(k);
    }
    let resp = match req.send().await {
        Ok(resp) => resp,
        Err(e) => {
            r.push(Status::Fail, item, format!("连不上 {url}：{e}"));
            return;
        }
    };
    let status = resp.status().as_u16();
    if status == 401 || status == 403 {
        r.push(Status::Fail, item, format!("key 无效（HTTP {status}）"));
        return;
    }
    if status != 200 {
        r.push(
            Status::Warn,
            item,
            format!("列不出模型（HTTP {status}），端点能连上，对话时再看"),
        );
        return;
    }
    let listed: Vec<String> = resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v.get("data").and_then(|d| d.as_array()).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|m| m.get("id").and_then(|i| i.as_str()).map(String::from))
        .collect();
    let missing: Vec<&String> = wanted.iter().filter(|m| !listed.contains(m)).collect();
    if missing.is_empty() {
        let what = if wanted.is_empty() {
            "能连上".to_string()
        } else {
            format!("能连上，要用的模型都在：{}", wanted.join("、"))
        };
        r.push(Status::Ok, item, what);
    } else {
        let names: Vec<&str> = missing.iter().map(|m| m.as_str()).collect();
        r.push(
            Status::Warn,
            item,
            format!("能连上，但模型列表里没有 {}，检查模型名是否写对", names.join("、")),
        );
    }
}

async fn check_engine(
    role: &str,
    engine: &ip_engines::EngineConfig,
    config: &Config,
    jail: &ip_tools::EngineJail,
    present: &(dyn Fn(&str) -> Option<String> + Sync),
    r: &mut Report,
) {
    check_engine_binary(role, engine, jail, present, r).await;
    check_native_sandbox(role, engine, r);
    if engine.auth() == ip_engines::AuthMode::Subscription {
        check_subscription(role, engine, config, r).await;
    }
}

/// 用订阅的引擎：调官方 CLI 的查状态命令，只看退出码，不读也不打印凭据（D-64）。
async fn check_subscription(role: &str, engine: &ip_engines::EngineConfig, config: &Config, r: &mut Report) {
    use ip_engines::subscription::{self, CliAction};
    let kind = engine.cli_kind();
    let item = format!("岗位 {role} 用的 {} 订阅", kind.label());
    let (dir, scope) = match config.codex_approval_home(role) {
        Some(dir) => (dir, format!(" --role {role}")),
        None => (subscription::dir(&config.data_dir, kind), String::new()),
    };
    let login = format!(
        "在主机上运行 `ip subscription login {}{scope} --config <ip.yaml>` 登录",
        kind.name()
    );
    if !dir.is_dir() {
        r.push(
            Status::Fail,
            item,
            format!("还没登录（没有 {}）：{login}", dir.display()),
        );
        return;
    }
    // `agy` 没有查状态的命令：经 ACP 开一个会话试试（D-65）。
    if kind == ip_engines::CliKind::Antigravity {
        match ip_engines::antigravity::probe_login(engine.command(), &dir).await {
            Ok(()) => r.push(Status::Ok, item, "已登录；只为部署主人工作".to_string()),
            Err(e) => r.push(Status::Fail, item, format!("{e}：{login}")),
        }
        return;
    }
    // 和派活时一样只给 PATH、HOME 和配置目录。
    let mut status = subscription::cli_command(engine.command(), kind, &dir, CliAction::Status);
    status.env_clear().env(kind.dir_env(), &dir);
    for var in ["PATH", "HOME"] {
        if let Some(value) = std::env::var_os(var) {
            status.env(var, value);
        }
    }
    status
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut status = tokio::process::Command::from(status);
    status.kill_on_drop(true);
    match tokio::time::timeout(Duration::from_secs(20), status.status()).await {
        Ok(Ok(s)) if s.success() => r.push(
            Status::Ok,
            item,
            "已登录；只为部署主人工作，主人在外部渠道的身份见 subscriptions.owner_ids".to_string(),
        ),
        Ok(Ok(_)) => r.push(Status::Fail, item, format!("没登录或登录已过期：{login}")),
        Ok(Err(e)) => r.push(Status::Fail, item, format!("运行 {} 失败：{e}", engine.command())),
        Err(_) => r.push(Status::Fail, item, "查登录状态超过 20 秒没有返回".to_string()),
    }
}

async fn check_engine_binary(
    role: &str,
    engine: &ip_engines::EngineConfig,
    jail: &ip_tools::EngineJail,
    present: &(dyn Fn(&str) -> Option<String> + Sync),
    r: &mut Report,
) {
    let item = format!("岗位 {role} 的 {} 引擎", engine.label());
    let command = engine.command();
    if let Some(var) = engine.api_key_env()
        && present(var).is_none()
    {
        r.push(Status::Fail, item, format!("环境变量 {var} 没有设置"));
        return;
    }
    // 和真正派活时一样不带 harness 的环境变量（里面有模型和渠道的密钥），只给 PATH 和 HOME；
    // 也和派活时一样包在外层沙箱里（D-73），引擎装在被藏起来的目录里时这里就能发现。
    let dir = std::env::temp_dir().join(format!("ip-check-engine-{}", std::process::id()));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        r.push(Status::Fail, item, format!("创建临时目录 {} 失败：{e}", dir.display()));
        return;
    }
    let mut run = jail.command(command, &dir, &[]);
    run.arg("--version").stdin(std::process::Stdio::null());
    if let Some(value) = std::env::var_os("HOME") {
        run.env("HOME", value);
    }
    let run = run.output();
    match tokio::time::timeout(Duration::from_secs(20), run).await {
        Ok(Ok(out)) if out.status.success() => {
            let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
            r.push(Status::Ok, item, format!("{} 可以运行：{version}", command));
        }
        Ok(Ok(out)) => r.push(
            Status::Fail,
            item,
            format!(
                "{} --version 失败（{}）：{}",
                command,
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ),
        Ok(Err(e)) => r.push(Status::Fail, item, format!("找不到或运行不了 {}：{e}", command)),
        Err(_) => r.push(Status::Fail, item, format!("{} --version 超过 20 秒没有返回", command)),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 外部引擎的外层沙箱（D-73）：能不能起，引擎自己的沙箱在里面能不能起。返回派活时用的那个，给后面核对引擎用。
async fn check_engine_jail(config: &Config, r: &mut Report) -> ip_tools::EngineJail {
    const ITEM: &str = "外部引擎沙箱";
    if config.engines.is_empty() {
        return ip_tools::EngineJail::None;
    }
    if !crate::sandbox_setup::wants_engine_jail(config) {
        let detail = match config.sandbox.mode {
            SandboxMode::Seatbelt => "macOS 上不包外层（Seatbelt 不能嵌套），只靠各引擎自己的沙箱",
            _ => "没有外层沙箱：引擎进程能读写服务能读写的所有文件，只靠各引擎自己的沙箱",
        };
        r.push(Status::Warn, ITEM, detail);
        return ip_tools::EngineJail::None;
    }
    match crate::sandbox_setup::engine_jail(config).await {
        Ok(jail) => {
            r.push(
                Status::Ok,
                ITEM,
                "bubblewrap 可用：引擎进程只能写本员工的目录，看不到数据目录里别人的东西和用户目录",
            );
            if let Some(problem) = jail.nested_problem() {
                r.push(
                    Status::Warn,
                    ITEM,
                    format!(
                        "外层里起不来 bubblewrap（引擎自己的沙箱要用），派活时不包外层、只靠引擎自己的沙箱：{problem}。Ubuntu 24.04 起 bwrap 的 AppArmor 规则可能不许嵌套"
                    ),
                );
                return ip_tools::EngineJail::None;
            }
            jail
        }
        Err(e) => {
            r.push(
                Status::Fail,
                ITEM,
                format!("{e}。可以写 sandbox: {{ engines: false }} 关掉外层，只靠引擎自己的沙箱"),
            );
            ip_tools::EngineJail::None
        }
    }
}

/// Claude Code 自带的沙箱（D-73）在 Linux 上要 bwrap 和 socat，缺了不报错、照常不进沙箱地执行命令。
fn check_native_sandbox(role: &str, engine: &ip_engines::EngineConfig, r: &mut Report) {
    let ip_engines::EngineConfig::ClaudeCode(c) = engine else {
        return;
    };
    if !c.sandbox || c.access != ip_engines::ClaudeCodeAccess::WorkspaceWrite || !cfg!(target_os = "linux") {
        return;
    }
    let missing: Vec<&str> = ["bwrap", "socat"].into_iter().filter(|b| which(b).is_none()).collect();
    if !missing.is_empty() {
        r.push(
            Status::Warn,
            format!("岗位 {role} 的 Claude Code 沙箱"),
            format!(
                "PATH 里找不到 {}，Claude Code 执行命令时不会进它自己的沙箱（如 sudo apt install bubblewrap socat）",
                missing.join("、")
            ),
        );
    }
}

fn which(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    #[test]
    fn sandbox_limits_config_defaults_and_zero() {
        use crate::config::SandboxConfig;
        const MIB: u64 = 1024 * 1024;
        let c: SandboxConfig = serde_saphyr::from_str("mode: bubblewrap\n").unwrap();
        assert_eq!(c.limits.resolve(), ip_tools::CommandLimits::default());
        let c: SandboxConfig =
            serde_saphyr::from_str("limits: { processes: 0, memory_mib: 512, tmp_mib: 64 }\n").unwrap();
        let l = c.limits.resolve();
        assert_eq!(l.processes, None, "0 表示不限");
        assert_eq!(l.memory, Some(512 * MIB));
        assert_eq!(
            l.file_size,
            ip_tools::CommandLimits::default().file_size,
            "省略用默认值"
        );
        assert_eq!(l.tmp_size, Some(64 * MIB));
        assert!(serde_saphyr::from_str::<SandboxConfig>("limits: { memory: 1 }\n").is_err());
    }

    #[test]
    fn compares_sandbox_limits() {
        use ip_tools::CommandLimits;
        let wanted = CommandLimits::default();
        let ok = limit_findings(&wanted, &wanted, Some("6.8.0-1017-azure\n"), false);
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].0, Status::Ok);
        assert!(ok[0].1.starts_with("已生效：最多 256 个进程"), "{}", ok[0].1);

        let observed = CommandLimits {
            processes: Some(63432),
            ..wanted
        };
        let bad = limit_findings(&wanted, &observed, None, false);
        assert_eq!(bad[0].0, Status::Fail);
        assert!(bad[0].1.contains("没有生效"), "{}", bad[0].1);

        let old = limit_findings(&wanted, &wanted, Some("5.10.0-28-amd64"), true);
        let warns: Vec<&str> = old
            .iter()
            .filter(|f| f.0 == Status::Warn)
            .map(|f| f.1.as_str())
            .collect();
        assert_eq!(warns.len(), 2, "{old:?}");
        assert!(warns[0].contains("root") && warns[1].contains("5.10"), "{warns:?}");

        // 没加上的项沿用服务自己的 rlimit，不算没生效。
        let none = limit_findings(&CommandLimits::NONE, &wanted, None, true);
        assert_eq!(
            none,
            vec![(
                Status::Warn,
                "全都不限：一条命令能用光整个容器或主机的进程数和内存".into()
            )]
        );
    }

    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    #[cfg(unix)]
    use ip_connectors::fake::slack::{Failure, FakeSlack};
    use serde_json::json;

    use super::*;

    #[cfg(unix)]
    /// 假的 OpenAI 兼容端点：只认 `Bearer good`，模型列表里只有 m1。
    async fn fake_endpoint() -> String {
        async fn models(headers: HeaderMap) -> axum::response::Response {
            let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
            if auth != Some("Bearer good") {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            axum::Json(json!({"object": "list", "data": [{"id": "m1"}]})).into_response()
        }
        let app = axum::Router::new().route("/v1/models", axum::routing::get(models));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/v1")
    }

    #[cfg(unix)]
    fn yaml(dir: &std::path::Path, endpoint: &str, slack: &str, codex: &str) -> String {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        // 登记了序列、还没拉过数据的目录。
        let public = dir.join("public");
        std::fs::create_dir_all(&public).unwrap();
        std::fs::write(
            public.join("catalog.yaml"),
            "source: 测试\nseries:\n  - { id: us_cpi, name: 美国 CPI, frequency: monthly, fetch: { fred: { id: CPIAUCSL } } }\n",
        )
        .unwrap();
        format!(
            r#"
data_dir: {data}
auth_token_env: IP_TOKEN
sandbox: {{ mode: none }}
endpoints:
  ep: {{ base_url: "{endpoint}", api_key_env: EP_KEY }}
  spare: {{ base_url: "{endpoint}", api_key_env: SPARE_KEY }}
roles:
  - {{ id: macro, description: 研报, model: {{ default: ep/m1, escalate: ep/m2 }} }}
  - {{ id: ops, description: 运维, model: {{ default: ep/unused }} }}
engines:
  ops: {{ kind: codex, command: "{codex}", api_key_env: CODEX_KEY }}
agents:
  - {{ id: macro-1, role: macro, name: 小宏 }}
  - {{ id: ops-1, role: ops, name: 小维 }}
data_sources:
  demo: {{ kind: csv_dir, path: "{demo}" }}
  public: {{ kind: csv_dir, path: "{public}" }}
channels:
  slack: {{ kind: slack, bot_token_env: SLACK_BOT, app_token_env: SLACK_APP, api_url: "{slack}" }}
"#,
            data = dir.join("data").display(),
            demo = examples.join("macro-data").display(),
            public = public.display(),
        )
    }

    fn status_of<'a>(r: &'a Report, item: &str) -> &'a Finding {
        r.findings
            .iter()
            .find(|f| f.item == item)
            .unwrap_or_else(|| panic!("没有检查 {item}：{}", r.render()))
    }

    /// 用 `#!/bin/sh` 写的假 Codex。
    #[cfg(unix)]
    #[tokio::test]
    async fn check_reports_each_part_of_the_config() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let codex = dir.path().join("codex");
        std::fs::write(&codex, "#!/bin/sh\necho codex-cli 0.99.0\n").unwrap();
        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
        let endpoint = fake_endpoint().await;
        let slack = FakeSlack::start().await;
        slack.set_scopes("chat:write,users:read");
        let mut config = Config::from_yaml(&yaml(
            dir.path(),
            &endpoint,
            &slack.api_url(),
            &codex.display().to_string(),
        ))
        .unwrap();
        let (_db, database) = crate::config::test_database();
        config.database = database;

        let all = |var: &str| match var {
            "EP_KEY" | "SPARE_KEY" => Some("good".to_string()),
            ip_store::testing::URL_ENV => std::env::var(var).ok(),
            _ => Some(format!("{var}-value")),
        };
        let r = check(&config, &all).await;
        assert!(!r.failed(), "{}", r.render());
        assert_eq!(status_of(&r, "访问令牌").status, Status::Ok);
        assert_eq!(status_of(&r, "数据目录").status, Status::Ok);
        assert_eq!(status_of(&r, "数据库").status, Status::Ok);
        assert_eq!(status_of(&r, "工具沙箱").status, Status::Warn);
        // m1 在列表里，m2 不在；用引擎的 ops 岗位的模型不检查。
        let ep = status_of(&r, "端点 ep");
        assert_eq!(ep.status, Status::Warn);
        assert!(
            ep.detail.contains("m2") && !ep.detail.contains("unused"),
            "{}",
            ep.detail
        );
        assert_eq!(status_of(&r, "数据源 demo").status, Status::Ok);
        let public = status_of(&r, "数据源 public");
        assert!(
            public.status == Status::Warn && public.detail.contains("ip data pull"),
            "{}",
            public.detail
        );
        let engine = status_of(&r, "岗位 ops 的 Codex 引擎");
        assert!(
            engine.status == Status::Ok && engine.detail.contains("codex-cli 0.99.0"),
            "{}",
            engine.detail
        );
        let channel = status_of(&r, "渠道 slack");
        assert!(channel.detail.contains("files:write 并重装应用"));
        assert!(
            channel.status == Status::Ok && channel.detail.contains("工作区 T1"),
            "{}",
            channel.detail
        );
        assert_eq!(slack.calls("apps.connections.open").len(), 1);
        assert!(r.render().ends_with("项失败\n"));

        // 密钥没设置、key 不对、令牌失效、codex 不存在：都算失败。
        let none = |var: &str| match var {
            "EP_KEY" => Some("wrong".to_string()),
            "SLACK_BOT" | "SLACK_APP" => Some("x".to_string()),
            _ => None,
        };
        slack.fail_next("auth.test", Failure::Error("invalid_auth".into()));
        let broken = yaml(dir.path(), &endpoint, &slack.api_url(), "/nonexistent/codex");
        let r = check(&Config::from_yaml(&broken).unwrap(), &none).await;
        assert!(r.failed());
        for item in ["访问令牌", "端点 ep", "岗位 ops 的 Codex 引擎", "渠道 slack"] {
            assert_eq!(status_of(&r, item).status, Status::Fail, "{item}：{}", r.render());
        }
        assert!(status_of(&r, "端点 ep").detail.contains("key 无效"));
        // 没有岗位用的备用端点缺 key 只提醒，不算失败。
        let spare = status_of(&r, "端点 spare");
        assert!(
            spare.status == Status::Warn && spare.detail.contains("SPARE_KEY"),
            "{}",
            spare.detail
        );
        assert!(status_of(&r, "岗位 ops 的 Codex 引擎").detail.contains("CODEX_KEY"));
        assert!(status_of(&r, "渠道 slack").detail.contains("invalid_auth"));
    }

    /// 假总控的 `/node/check`：只认 `Bearer ipn_good`，回的协议版本由 `protocol` 定。
    async fn fake_hub_check(protocol: u32) -> String {
        let app = axum::Router::new().route(
            "/node/check",
            axum::routing::get(move |headers: HeaderMap| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
                if auth != Some("Bearer ipn_good") {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                axum::Json(json!({"node_id": "node_1", "name": "北京一号", "hub_name": "总部", "protocol": protocol}))
                    .into_response()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/")
    }

    /// 节点（D-68）：令牌没设、令牌被吊销、连不上、协议版本不同都算失败。
    #[tokio::test]
    async fn check_node_asks_the_hub() {
        let node = |url: &str| -> crate::config::NodeConfig {
            serde_json::from_value(json!({"hub_url": url, "token_env": "IP_NODE_TOKEN"})).unwrap()
        };
        let http = reqwest::Client::new();
        let run = |url: String, token: Option<&'static str>| {
            let http = http.clone();
            async move {
                let mut r = Report::default();
                let env = move |var: &str| (var == "IP_NODE_TOKEN").then(|| token.map(String::from)).flatten();
                check_node(&node(&url), &http, &env, &mut r).await;
                r.findings.into_iter().next().unwrap()
            }
        };
        let hub = fake_hub_check(crate::node_wire::NODE_PROTOCOL).await;
        let ok = run(hub.clone(), Some("ipn_good")).await;
        assert_eq!(ok.status, Status::Ok, "{}", ok.detail);
        assert_eq!(ok.detail, "已连上总控「总部」，节点名「北京一号」");
        let revoked = run(hub.clone(), Some("ipn_old")).await;
        assert_eq!(revoked.status, Status::Fail);
        assert!(revoked.detail.contains("无效或已被吊销"), "{}", revoked.detail);
        let unset = run(hub, None).await;
        assert!(
            unset.status == Status::Fail && unset.detail.contains("IP_NODE_TOKEN"),
            "{}",
            unset.detail
        );
        let newer = run(
            fake_hub_check(crate::node_wire::NODE_PROTOCOL + 1).await,
            Some("ipn_good"),
        )
        .await;
        assert!(
            newer.status == Status::Fail && newer.detail.contains("升级"),
            "{}",
            newer.detail
        );
        let down = run("http://127.0.0.1:1".into(), Some("ipn_good")).await;
        assert!(
            down.status == Status::Fail && down.detail.contains("连不上"),
            "{}",
            down.detail
        );
    }

    #[tokio::test]
    async fn sandbox_warning_matches_shell_policy() {
        let mut config = Config::from_yaml(
            r#"
sandbox: { mode: none }
endpoints:
  ep: { base_url: "http://127.0.0.1:1" }
roles:
  - { id: worker, description: test, model: { default: ep/m } }
agents:
  - { id: a, role: worker, name: test }
"#,
        )
        .unwrap();
        for allow in [false, true] {
            config.unisolated_shell = allow;
            let mut report = Report::default();
            check_sandbox(&config, &mut report).await;
            let warning = status_of(&report, "工具沙箱");
            assert_eq!(warning.status, Status::Warn);
            assert!(warning.detail.contains("无隔离模式"));
            if cfg!(windows) && !allow {
                assert!(warning.detail.contains("不执行"));
                assert!(!warning.detail.contains("直接运行"));
            } else {
                for text in ["服务账号权限", "网络隔离", "资源上限", "一次性调试"] {
                    assert!(warning.detail.contains(text), "{}", warning.detail);
                }
            }
        }
        assert!(!crate::sandbox_setup::SANDBOX_HELP.contains("none"));
    }

    /// 连不上的 MCP 服务器逐个列为失败，写明服务仍会启动、哪些岗位用不了它。
    #[tokio::test]
    async fn check_lists_each_unreachable_mcp_server() {
        let dir = tempfile::tempdir().unwrap();
        let text = format!(
            r#"
data_dir: {data}
sandbox: {{ mode: none }}
endpoints:
  ep: {{ base_url: "http://127.0.0.1:1" }}
roles:
  - {{ id: macro, description: 研报, model: {{ default: ep/m1 }} }}
agents:
  - {{ id: macro-1, role: macro, name: 小宏 }}
mcp_servers:
  broken: {{ command: /nonexistent/mcp-server, roles: [macro] }}
  nokey: {{ command: "true", env_from: {{ TOKEN: IP_TEST_SURELY_UNSET_VAR }} }}
"#,
            data = dir.path().join("data").display(),
        );
        let r = check(&Config::from_yaml(&text).unwrap(), &|_| None).await;
        assert!(r.failed());
        let broken = status_of(&r, "MCP 服务器 broken");
        assert_eq!(broken.status, Status::Fail);
        assert!(
            broken.detail.contains("服务仍会启动") && broken.detail.contains("macro 用不了"),
            "{}",
            broken.detail
        );
        let nokey = status_of(&r, "MCP 服务器 nokey");
        assert!(
            nokey.detail.contains("IP_TEST_SURELY_UNSET_VAR") && nokey.detail.contains("所有岗位"),
            "{}",
            nokey.detail
        );
        assert!(
            !r.findings.iter().any(|f| f.item == "MCP 服务器"),
            "一个都没连上时不报“连上了”：{}",
            r.render()
        );
    }
}
