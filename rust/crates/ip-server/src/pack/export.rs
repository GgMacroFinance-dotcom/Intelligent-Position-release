//! 导出（`docs/ip/desktop.md` 5.1、5.2）。只带当前内容，不带对话、历史、密钥和主机的连接设置。
//! 字段逐个写进 `ip-pack` 的类型，配置里新加的东西不会自己漏进来。

use std::collections::BTreeMap;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use anyhow::{Context, bail};
use ip_core::RoleId;
use ip_pack::{Finding, Memory, MemoryText, Pack, ToolNeed};
use ip_router::RouterSpec;
use ip_runtime::memory::{self, Layer};
use ip_store::Store;

use super::SOURCE_KEY;
use super::needs::Declared;
use crate::config::Config;

/// 给 `tool_needs` 补的说明，由导出的人填。
#[derive(Clone, Debug, Default)]
pub struct ToolNote {
    pub purpose: String,
    pub homepage: Option<String>,
}

#[derive(Default)]
pub struct ExportOptions<'a> {
    /// 包的名字，给导入的人看。
    pub name: String,
    /// 团队上下文仓库的目录；没有时包里不带团队上下文。
    pub context: Option<&'a Path>,
    /// MCP 服务器当时列出的工具（[`listed_tools`]），给没写工具白名单的服务器用。
    pub listed_tools: BTreeMap<String, Vec<String>>,
    pub tool_notes: BTreeMap<String, ToolNote>,
    /// 桌面版的用户在“工具”页接的 MCP 服务器，不在 `ip.yaml` 里。包里同样只剩声明。
    pub app_servers: BTreeMap<String, ip_mcp::ServerConfig>,
    /// 来源 id；省略时用这台主机自己的（第一次导出时生成）。
    pub source: Option<String>,
}

/// 导出的结果。`pack` 里像密钥的内容**已经抹掉**；`findings` 不为空时，要人改掉原文、
/// 或明确同意“抹掉再导出”，才能把它写成文件。没有办法拿到没抹过的。
pub struct Exported {
    pub pack: Pack,
    pub findings: Vec<Finding>,
    /// 要让导出的人知道的事。
    pub notes: Vec<String>,
}

/// 把现在生效的组织（`base` 是 ip.yaml，加上数据库里在线改过的）装进包。
pub async fn export(base: &Config, store: &Store, options: ExportOptions<'_>) -> anyhow::Result<Exported> {
    let overlay = crate::org_admin::read(store).await.map_err(anyhow::Error::msg)?;
    let config = overlay.apply(base);
    let mut effective = config.clone();
    // 桌面版的岗位可以写着本机没有的端点，查合不合法时先换上默认模型。包里带的还是原来写的。
    effective.fall_back_to_default_model();
    effective
        .validate()
        .context("控制台改过的组织和现在的 ip.yaml 对不上，先改好再导出")?;
    let router = match store.setting(crate::rules::SPEC_KEY).await? {
        Some(saved) => serde_json::from_value::<RouterSpec>(saved).context("读已保存的路由规则")?,
        None => config.router.clone(),
    };

    let mut notes = Vec::new();
    let declared = super::declared(store).await.map_err(anyhow::Error::msg)?;
    let mut pack = Pack {
        org: org(&config, &options, &declared, &mut notes),
        router: Some(router),
        ..Pack::default()
    };
    for role in &config.roles {
        let memory = role_memory(store, &role.id).await?;
        if memory != Memory::default() {
            pack.memory.insert(role.id.to_string(), memory);
        }
    }
    match options.context {
        Some(dir) => {
            let dir = dir.to_path_buf();
            let shown = dir.display().to_string();
            let mut snapshot = tokio::task::spawn_blocking(move || tcms_embed::pack::snapshot(&dir))
                .await?
                .with_context(|| format!("读团队上下文仓库 {shown}"))?;
            snapshot.files.retain(|path, _| match ip_pack::check_path(path) {
                Ok(()) => true,
                Err(why) => {
                    notes.push(format!("团队上下文的 {path} 没带：路径{why}"));
                    false
                }
            });
            if !snapshot.left_out.is_empty() {
                notes.push(format!(
                    "团队上下文仓库里这些不是条目的文件没带：{}",
                    snapshot.left_out.join("、")
                ));
            }
            name_roles(&config, &mut snapshot, &mut notes);
            notes.extend(unknown_roles(&config, &snapshot));
            pack.context = snapshot.files;
            pack.manifest.context_commit = snapshot.commit;
        }
        None if !config.team_context.roles.is_empty() => {
            notes.push("没带团队上下文：要带的话给出上下文仓库的目录".into());
        }
        None => {}
    }
    pack.manifest.exported_ms = ip_core::now_ms();
    pack.manifest.source = match options.source {
        Some(id) => id,
        None => source_id(store).await?,
    };
    pack.manifest.name = options.name;
    pack.manifest.kernel = env!("CARGO_PKG_VERSION").into();
    pack.manifest.left_out = left_out(&config, &options.app_servers);

    let (findings, unread) = pack.redact(&|text| tcms_embed::pack::redact(text))?;
    if !unread.is_empty() {
        notes.push(format!(
            "这些附件不是文字，没法检查里面有没有密钥，请自己看一眼：{}",
            unread.join("、")
        ));
    }
    Ok(Exported { pack, findings, notes })
}

/// 包里的团队上下文有几条：数条目自己的那行标记，归档和被取代的不算。
pub fn count_entries(context: &std::collections::BTreeMap<String, Vec<u8>>) -> usize {
    let entry = |line: &str| {
        line.trim_start().starts_with("<!-- ctx ")
            && !line.contains(" status=archived")
            && !line.contains(" status=superseded")
    };
    context
        .iter()
        .filter(|(path, _)| path.ends_with(".md") && !path.starts_with("assets/"))
        .map(|(_, body)| String::from_utf8_lossy(body).lines().filter(|l| entry(l)).count())
        .sum()
}

/// 两边的岗位名可以不一样（`team_context.roles.<岗位>.role`），这个对应关系包里不带，所以统一成 I.P. 的岗位 id。
fn name_roles(config: &Config, snapshot: &mut tcms_embed::pack::Snapshot, notes: &mut Vec<String>) {
    let mut renamed: BTreeMap<&str, &RoleId> = BTreeMap::new();
    for (role, t) in &config.team_context.roles {
        let theirs = t.role.as_deref().unwrap_or(role.as_str());
        if let Some(first) = renamed.insert(theirs, role) {
            notes.push(format!(
                "岗位 {first} 和 {role} 共用团队上下文里的岗位 {theirs}，它专属的条目导出后只有 {first} 看得到"
            ));
            continue;
        }
        if let Err(why) = snapshot.rename_role(theirs, role.as_str(), t.team.as_deref()) {
            notes.push(format!(
                "团队上下文里的岗位 {theirs} 没能改名成 {role}（{why}），导入后 {role} 看不到它专属的条目"
            ));
        }
    }
}

/// 团队上下文里有、但包里没有这个岗位的：导入后没有员工看得到。
fn unknown_roles(config: &Config, snapshot: &tcms_embed::pack::Snapshot) -> Option<String> {
    let dirs: std::collections::BTreeSet<&str> = snapshot
        .files
        .keys()
        .filter_map(|path| path.split_once('/')?.0.strip_prefix("role-"))
        .filter(|role| !config.roles.iter().any(|r| r.id.as_str() == *role))
        .collect();
    (!dirs.is_empty()).then(|| {
        format!(
            "团队上下文里有岗位 {} 专属的条目，但配置里没有同名的岗位，导入后没有员工看得到；\
             两边名字不一样时在 team_context.roles 里写 role",
            dirs.into_iter().collect::<Vec<_>>().join("、")
        )
    })
}

/// 写成文件：先写到旁边的临时文件，按导入的规则读一遍，没问题再改名。目标已经在时换掉。
pub fn write_file(pack: &Pack, out: &Path) -> anyhow::Result<()> {
    let Some(name) = out.file_name() else {
        bail!("{} 不是文件名", out.display());
    };
    let mut partial = name.to_os_string();
    partial.push(".partial");
    let partial = out.with_file_name(partial);
    let written = (|| {
        let file = std::fs::File::create(&partial).with_context(|| format!("创建 {}", partial.display()))?;
        let file = pack
            .write(BufWriter::new(file))?
            .into_inner()
            .map_err(|e| e.into_error())?;
        file.sync_all()?;
        ip_pack::read(BufReader::new(std::fs::File::open(&partial)?)).context("导出的包自己读不回来")?;
        std::fs::rename(&partial, out).with_context(|| format!("写 {}", out.display()))
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// 各个 MCP 服务器现在列出的工具（原名）。
pub fn listed_tools(hub: &ip_mcp::McpHub, config: &Config) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for role in &config.roles {
        for spec in hub.specs_for(&role.id) {
            let Some((server, tool)) = spec.name.strip_prefix("mcp__").and_then(|n| n.split_once("__")) else {
                continue;
            };
            let tools = out.entry(server.to_string()).or_default();
            if !tools.iter().any(|t| t == tool) {
                tools.push(tool.to_string());
            }
        }
    }
    for tools in out.values_mut() {
        tools.sort();
    }
    out
}

/// 命令行用：没写工具白名单的 MCP 服务器，现连上问一次它有哪些工具。连不上的不算错，导出时会提示。
/// 写了白名单的、团队上下文系统自己的都不用连。
pub async fn connect_and_list_tools(config: &Config) -> BTreeMap<String, Vec<String>> {
    let ask: BTreeMap<String, ip_mcp::ServerConfig> = config
        .mcp_servers
        .iter()
        .filter(|(id, server)| server.tools.is_empty() && !is_team_context(config, id))
        .map(|(id, server)| (id.clone(), server.clone()))
        .collect();
    if ask.is_empty() {
        return BTreeMap::new();
    }
    match ip_mcp::McpHub::connect(&ask).await {
        Ok(hub) => {
            let tools = listed_tools(&hub, config);
            hub.shutdown().await;
            tools
        }
        Err(e) => {
            tracing::warn!("连外部工具失败：{e}");
            BTreeMap::new()
        }
    }
}

async fn source_id(store: &Store) -> anyhow::Result<String> {
    if let Some(saved) = store.setting(SOURCE_KEY).await?
        && let Some(id) = saved.as_str()
    {
        return Ok(id.to_string());
    }
    let id = uuid::Uuid::new_v4().to_string();
    store.put_setting(SOURCE_KEY, id.clone().into()).await?;
    Ok(id)
}

async fn role_memory(store: &Store, role: &RoleId) -> anyhow::Result<Memory> {
    let layer = async |layer| -> anyhow::Result<Option<MemoryText>> {
        Ok(memory::get(store, layer, role).await?.map(|e| MemoryText {
            text: e.text,
            updated_ms: e.updated_ms,
        }))
    };
    Ok(Memory {
        notes: layer(Layer::Notes).await?,
        summary: layer(Layer::Summary).await?,
    })
}

fn org(config: &Config, options: &ExportOptions<'_>, declared: &[Declared], notes: &mut Vec<String>) -> ip_pack::Org {
    // 组长临时派的小兵做完就没了（D-59），不带。
    let agents = config.agents.iter().filter(|a| a.lifecycle.is_persistent());
    ip_pack::Org {
        org_prompt: config.org_prompt.clone(),
        utc_offset: config.utc_offset.clone(),
        roles: config.roles.iter().map(role).collect(),
        agents: agents.map(agent).collect(),
        schedules: config.schedules.iter().map(schedule).collect(),
        tool_needs: tool_needs(config, options, declared, notes),
    }
}

pub(super) fn role(r: &ip_core::Role) -> ip_pack::Role {
    ip_pack::Role {
        id: r.id.to_string(),
        name: r.name.clone(),
        squad_name: r.squad_name.clone(),
        description: r.description.clone(),
        model: ip_pack::Model {
            default: r.model.default.clone(),
            escalate: r.model.escalate.clone(),
        },
        budget_per_day_usd: r.budget_per_day_usd,
        coordinator: r.coordinator,
        approve_completion: r.approve_completion,
        report_plan: r.report_plan,
        spawn_sub_agents: r.spawn_sub_agents,
        max_sub_agents: r.max_sub_agents,
    }
}

pub(super) fn agent(a: &crate::config::AgentConfig) -> ip_pack::Agent {
    ip_pack::Agent {
        id: a.id.clone(),
        role: a.role.clone(),
        name: a.name.clone(),
        tools: a.tools,
        celestial_style: a.celestial_style.clone(),
        lead: a.lead.clone(),
        specialty: a.specialty.clone(),
        charm_style: a.charm_style.clone(),
        charm_tone: a.charm_tone.clone(),
        model: a.model.clone(),
    }
}

pub(super) fn schedule(s: &crate::schedule::ScheduleSpec) -> ip_pack::Schedule {
    ip_pack::Schedule {
        id: s.id.clone(),
        description: s.description.clone(),
        cron: s.cron.clone(),
        utc_offset: Some(s.utc_offset.clone()),
        to: s.to.as_ref().map(|t| ip_pack::ScheduleTarget {
            role: t.role.to_string(),
            agent: t.agent.as_ref().map(ToString::to_string),
            escalate: t.escalate,
        }),
        text: s.text.clone(),
        retries: Some(s.retries),
    }
}

/// 团队上下文系统自己的 MCP 服务器不算外部工具：桌面版里它编在内核里。
fn is_team_context(config: &Config, server: &str) -> bool {
    config.team_context.roles.values().any(|t| t.server == server)
}

/// 接上的外部工具写成声明，再加上以前导入的包声明过的：没接上的也要留着，不然从桌面版再导出就丢了。
fn tool_needs(
    config: &Config,
    options: &ExportOptions<'_>,
    declared: &[Declared],
    notes: &mut Vec<String>,
) -> Vec<ToolNeed> {
    let exists = |role: &str| config.roles.iter().any(|r| r.id.as_str() == role);
    let mut before: BTreeMap<&str, ToolNeed> = BTreeMap::new();
    for Declared { need, .. } in declared {
        let known = before.entry(&need.id).or_insert_with(|| ToolNeed {
            id: need.id.clone(),
            ..ToolNeed::default()
        });
        add_missing(&mut known.roles, need.roles.iter().filter(|r| exists(r)));
        add_missing(&mut known.tools, &need.tools);
        if known.purpose.is_empty() {
            known.purpose.clone_from(&need.purpose);
        }
        if known.homepage.is_none() {
            known.homepage.clone_from(&need.homepage);
        }
    }
    let servers: BTreeMap<&String, &ip_mcp::ServerConfig> = config
        .mcp_servers
        .iter()
        .filter(|(id, _)| !is_team_context(config, id))
        .chain(&options.app_servers)
        .collect();

    let mut needs = Vec::new();
    for (&id, server) in &servers {
        let before = before.remove(id.as_str()).unwrap_or_default();
        let mut tools = if server.tools.is_empty() {
            options.listed_tools.get(id).cloned().unwrap_or_default()
        } else {
            server.tools.clone()
        };
        add_missing(&mut tools, &before.tools);
        if tools.is_empty() {
            notes.push(format!(
                "外部工具 {id} 没写工具白名单，现在也没连上，包里不知道它有哪些工具"
            ));
        }
        let note = options.tool_notes.get(id).cloned().unwrap_or_default();
        let purpose = if note.purpose.is_empty() {
            before.purpose
        } else {
            note.purpose
        };
        if purpose.is_empty() {
            notes.push(format!("外部工具 {id} 没写用途，导入的人只看得到名字"));
        }
        // 没写岗位的服务器，所有岗位都能用。
        let mut roles: Vec<String> = if server.roles.is_empty() {
            config.roles.iter().map(|r| r.id.to_string()).collect()
        } else {
            // 在“工具”页给过的岗位，后来可能删掉了。
            let given = server.roles.iter().map(ToString::to_string);
            given.filter(|r| exists(r)).collect()
        };
        add_missing(&mut roles, &before.roles);
        needs.push(ToolNeed {
            id: id.clone(),
            roles,
            purpose,
            tools,
            homepage: note.homepage.or(before.homepage),
        });
    }
    // 声明了、这里没接的；用它的岗位都删掉了的不带。
    needs.extend(before.into_values().filter(|n| !n.roles.is_empty()));
    needs.sort_by(|a, b| a.id.cmp(&b.id));
    for id in options.tool_notes.keys().filter(|id| !servers.contains_key(id)) {
        notes.push(format!("配置里没有外部工具 {id}，给它写的说明没用上"));
    }
    needs
}

/// 把 `more` 里没有的接在后面。
fn add_missing<'a>(list: &mut Vec<String>, more: impl IntoIterator<Item = &'a String>) {
    for x in more {
        if !list.contains(x) {
            list.push(x.clone());
        }
    }
}

/// 来源用了、但没带的东西。只写名字，不写地址、命令和变量名。
fn left_out(config: &Config, app_servers: &BTreeMap<String, ip_mcp::ServerConfig>) -> Vec<String> {
    let mut out = Vec::new();
    let servers = config.mcp_servers.keys().filter(|id| !is_team_context(config, id));
    for id in servers.chain(app_servers.keys()) {
        out.push(format!("外部工具 {id} 的接法"));
    }
    for (role, engine) in &config.engines {
        out.push(format!("岗位 {role} 用的外部引擎 {}", engine.label()));
    }
    for name in config.data_sources.keys() {
        out.push(format!("数据源 {name}"));
    }
    for name in config.channels.keys() {
        out.push(format!("外部渠道 {name}"));
    }
    for a in config.agents.iter().filter(|a| a.workspace.is_some()) {
        out.push(format!("员工 {} 指定的工作目录", a.id));
    }
    if !config.action_approvals.roles.is_empty() {
        out.push("高危操作的审批规则".into());
    }
    out
}
