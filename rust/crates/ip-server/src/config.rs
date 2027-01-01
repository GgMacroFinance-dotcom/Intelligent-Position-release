//! `ip.yaml`：服务的全部配置，一个文件描述整个组织。
//!
//! ```yaml
//! data_dir: ./data                 # 员工工作目录等；相对路径以配置文件所在目录为准
//! database: { url_env: IP_DATABASE_URL, schema: ip }  # PostgreSQL；连接串（含密码）放在环境变量里
//! auth_token_env: IP_TOKEN         # 访问令牌所在的环境变量；监听非本机地址时必填
//! allowed_origins: [https://ip.example.com]  # 反向代理改写了 Host 时，控制台对外的地址
//! push: { contact: mailto:ops@example.com }   # Web Push 的联系方式，推送服务有问题时找谁；Safari 要有
//!                                  # hosts: [push.example.com] 另外放行的推送服务（手机 App 的推送中转）
//! utc_offset: "+08:00"             # 员工看到的消息时间按这个时区显示；省略时是 UTC
//! org_prompt: |
//!   你在一家 AI 原生的研究机构工作。结论先行，引用数据注明来源。
//! sandbox: { mode: bubblewrap, network: false }   # limits: 每条命令的资源上限，见 SandboxLimitsConfig
//! endpoints:
//!   deepseek: { base_url: https://api.deepseek.com/v1, api_key_env: DEEPSEEK_API_KEY, max_concurrency: 16 }
//!   local:    { base_url: http://gpu-box:8000/v1 }
//! roles:
//!   - id: macro-researcher
//!     name: 宏观研究员
//!     description: 跟踪宏观数据，撰写研究报告。
//!     model: { default: deepseek/deepseek-chat }
//! agents:
//!   - { id: macro-1, role: macro-researcher, name: 小宏 }
//! ```

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use ip_core::{Agent, AgentId, OrgSpec, Role, RoleId};
use ip_router::{Router, RouterSpec};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
    /// 存储用的 PostgreSQL（`docs/ip/postgres-migration-plan.md`）。省略时连接串从 `IP_DATABASE_URL` 读，
    /// 表放在 schema `ip`。
    #[serde(default)]
    pub database: DatabaseConfig,
    #[serde(default)]
    pub auth_token_env: Option<String>,
    /// 除同源外，还允许从哪些地址打开的控制台连 `/ws`（`scheme://主机[:端口]`）。
    /// 反向代理把 `Host` 改成上游地址时要写上对外的地址，否则浏览器的连接会被拒绝。
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    #[serde(default)]
    pub org_prompt: String,
    /// 员工看到的消息时间按哪个时区显示，写成相对 UTC 的偏移，如 `+08:00`。默认 `+00:00`（UTC）。
    /// 只管显示；每日预算仍按 UTC 0 点重置，定时任务用各自的 `utc_offset`。
    #[serde(default)]
    pub utc_offset: Option<String>,
    #[serde(default)]
    pub sandbox: SandboxConfig,
    /// Windows 上没有隔离也执行 shell（`Toolbox::allow_unisolated_shell`）。只给 `ip eval` 和 `ip desktop` 用，
    /// 后者同时打开“每条命令先问人”的硬规则（docs/ip/desktop.md 6.2）。故意不能写在配置文件里：`ip serve` 不该有办法打开它。
    #[serde(skip)]
    pub unisolated_shell: bool,
    /// 只给 `ip desktop` 用：用户在 App 里选的模型 `<端点>/<模型>`（`OPENIP_MODEL`）。岗位等写的端点不在时用它，
    /// 见 [`Config::fall_back_to_default_model`]。
    #[serde(skip)]
    pub default_model: Option<String>,
    /// 本机界面保存的模型槽，含还没有分配岗位或价格的槽。
    #[serde(skip)]
    pub local_model_slots: Vec<String>,
    #[serde(default)]
    pub max_steps: Option<u32>,
    /// 上下文超过这么多字时压缩较早的对话；0 表示不压缩。
    #[serde(default)]
    pub context_budget_chars: Option<usize>,
    /// 岗位记忆：默认开，`enabled: false` 关掉（`docs/ip/context-memory-design.md`）。
    #[serde(default)]
    pub memory: ip_runtime::memory::MemoryConfig,
    #[serde(default)]
    pub endpoints: BTreeMap<String, EndpointConfig>,
    /// 外部 MCP 服务器：`command`（stdio 子进程，不在沙箱里）或 `url`（远程，Streamable HTTP）。
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, ip_mcp::ServerConfig>,
    /// 团队上下文：哪些岗位接团队上下文系统，各用 `mcp_servers` 里的哪一项（`docs/ip/team-context.md`）。
    #[serde(default)]
    pub team_context: ip_runtime::team::TeamContextConfig,
    /// 高危操作先问人（`docs/ip/m2-spec.md` D-67）：哪些岗位的哪些操作要人批准才执行，等多久。
    #[serde(default)]
    pub action_approvals: ip_runtime::action_approval::ActionApprovalConfig,
    /// 数据源：员工用 `data_catalog`、`data_series` 查数据。
    #[serde(default)]
    pub data_sources: BTreeMap<String, ip_data::SourceConfig>,
    #[serde(default)]
    pub roles: Vec<Role>,
    /// 外部渠道：键是渠道名，比如 `slack`（`docs/ip/m2-spec.md` D-16）。
    #[serde(default)]
    pub channels: BTreeMap<String, ChannelConfig>,
    /// 外部引擎：键是岗位 id，这个岗位的每一轮交给引擎，不走内置循环（`docs/ip/m2-spec.md` D-21）。
    #[serde(default)]
    pub engines: BTreeMap<String, ip_engines::EngineConfig>,
    /// 部署主人的订阅：引擎写 `auth: subscription` 时用（`docs/ip/m2-spec.md` D-64）。
    #[serde(default)]
    pub subscriptions: SubscriptionsConfig,
    #[serde(default)]
    pub agents: Vec<AgentConfig>,
    /// 路由规则：没指定员工的消息按它分派。
    #[serde(default)]
    pub router: RouterSpec,
    /// 定时任务：到点给岗位或员工发一条消息。
    #[serde(default)]
    pub schedules: Vec<crate::schedule::ScheduleSpec>,
    /// Web Push（`docs/ip/m2-spec.md` D-33）。
    #[serde(default)]
    pub push: PushConfig,
    /// 总控（`docs/ip/multi-node.md`，D-68）：这台主机让别的主机作为节点连上来，控制台在这里切换节点。
    #[serde(default)]
    pub hub: Option<HubConfig>,
    /// 节点（D-68）：这台主机连到哪个总控。和 `hub` 不能同时写（不做级联）。
    #[serde(default)]
    pub node: Option<NodeConfig>,
}

/// 总控的设置（D-68）。写了这一段（且 `enabled` 不是 false）就打开总控：多出 `POST /node/join` 和 `/node`。
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 节点加入时显示的名字；总控自己作为节点（`local`）时也叫这个。
    #[serde(default = "default_hub_name")]
    pub name: String,
    /// 总控对外的地址（`https://...`），用来拼节点要运行的加入命令。不写时加入命令里的地址要人自己填。
    #[serde(default)]
    pub public_url: Option<String>,
    /// 转发给节点的请求多少秒没回就算超时，默认 30。上传附件固定 120 秒。
    #[serde(default)]
    pub call_timeout_secs: Option<u64>,
}

/// 节点的设置（D-68）。`ip node join` 会写这一段。
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeConfig {
    /// 总控的地址，只接受 https（本机和 `*.ts.net` 也可以用 http）。
    pub hub_url: String,
    /// 节点令牌在哪个环境变量里（令牌本身放密钥文件，不写进 ip.yaml）。
    pub token_env: String,
    /// 总控转来的请求最多按哪档权限用：`admin`（默认）或 `daily`。设成 `daily` 时，改岗位、记忆、路由规则
    /// 只能在节点本机做，总控被攻破时损失小一些。
    #[serde(default = "default_node_scope")]
    pub max_scope: crate::devices::Scope,
}

fn default_hub_name() -> String {
    "总控".into()
}

fn default_node_scope() -> crate::devices::Scope {
    crate::devices::Scope::Admin
}

impl Config {
    /// 打开了的总控设置。
    pub fn hub(&self) -> Option<&HubConfig> {
        self.hub.as_ref().filter(|h| h.enabled)
    }
}

/// 部署主人的订阅（D-64）。登录用 `ip subscription login`，凭据由官方 CLI 自己存，不写在这里。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubscriptionsConfig {
    /// 主人在外部渠道里的身份，写法 `<渠道>:<用户 id>`，如 `slack:U012ABCDEF`。控制台的人一律算主人；
    /// 别人发起的工作不能用订阅。
    #[serde(default)]
    pub owner_ids: Vec<String>,
}

/// Web Push 的设置。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushConfig {
    /// VAPID 的 `sub`：`mailto:` 或 `https://` 开头。推送服务有问题时联系谁；Safari 没有它会拒收。
    #[serde(default)]
    pub contact: Option<String>,
    /// 另外放行的推送服务主机名，比如手机 App 的推送中转（m2-spec D-35）。只写主机名，不带 `https://` 和端口。
    #[serde(default)]
    pub hosts: Vec<String>,
}

/// `push.hosts` 的一项要是一个普通的域名：至少两段，每段是字母、数字和 `-`，最后一段不是纯数字（挡掉 IP）。
fn push_host_ok(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let label_ok = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    host.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(label_ok)
        && !labels.last().is_some_and(|l| l.chars().all(|c| c.is_ascii_digit()))
        && !host.eq_ignore_ascii_case("localhost")
        && !labels.last().is_some_and(|l| l.eq_ignore_ascii_case("localhost"))
}

fn default_data_dir() -> PathBuf {
    PathBuf::from("data")
}

/// 连哪个 PostgreSQL。连接串里有密码，所以 `ip.yaml` 只写环境变量的名字。
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseConfig {
    /// 连接串所在的环境变量，如 `postgres://ip_app:密码@127.0.0.1:5432/ip`。
    #[serde(default = "default_database_url_env")]
    pub url_env: String,
    /// I.P. 的表放在这个 schema 里。和团队上下文系统共用一个库时，它用 `tcms`。
    #[serde(default = "default_database_schema")]
    pub schema: String,
    /// 读连接池的大小；写入另有一条连接。
    #[serde(default = "default_database_max_connections")]
    pub max_connections: usize,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url_env: default_database_url_env(),
            schema: default_database_schema(),
            max_connections: default_database_max_connections(),
        }
    }
}

impl DatabaseConfig {
    /// 从环境变量读出连接串。`env` 是读环境变量的函数，`ip check` 测试时可以换掉。
    pub fn resolve(&self, env: &dyn Fn(&str) -> Option<String>) -> Result<ip_store::DbConfig, String> {
        let url = env(&self.url_env)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("环境变量 {} 没有设置（PostgreSQL 连接串）", self.url_env))?;
        let mut config = ip_store::DbConfig::new(url);
        config.schema.clone_from(&self.schema);
        config.max_connections = self.max_connections;
        Ok(config)
    }
}

/// 测试用：一个临时 schema 和指向它的配置。返回的 `TestDb` 活着时 schema 留着。
/// `database` 配置只用于 PostgreSQL，所以不看 `IP_TEST_BACKEND`。
#[cfg(test)]
pub(crate) fn test_database() -> (ip_store::testing::TestDb, DatabaseConfig) {
    let db = ip_store::testing::TestDb::on(ip_store::testing::Backend::Postgres);
    let config = DatabaseConfig {
        url_env: ip_store::testing::URL_ENV.into(),
        schema: db.config().schema.clone(),
        max_connections: 2,
    };
    (db, config)
}

fn default_database_url_env() -> String {
    "IP_DATABASE_URL".into()
}

fn default_database_schema() -> String {
    ip_store::DbConfig::DEFAULT_SCHEMA.into()
}

fn default_database_max_connections() -> usize {
    ip_store::DbConfig::DEFAULT_MAX_CONNECTIONS
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxConfig {
    #[serde(default)]
    pub mode: SandboxMode,
    /// 工具进程能否联网。
    #[serde(default)]
    pub network: bool,
    /// 每条 shell 命令的资源上限，只在 `mode: bubblewrap` 时生效。
    #[serde(default)]
    pub limits: SandboxLimitsConfig,
    /// 外部引擎（Codex、Claude Code、Antigravity）的进程是否包一层 bubblewrap（D-73），只在 `mode: bubblewrap` 时生效。
    /// 默认开；引擎自己的沙箱在外层里起不来、又不想关掉引擎自己的沙箱时，可以写 false。
    #[serde(default = "default_true")]
    pub engines: bool,
    /// 外部引擎沙箱里额外只读可见的路径。引擎装在被藏起来的目录（如 `/home`）下、自动找不全时写在这里。
    #[serde(default)]
    pub engine_read_paths: Vec<PathBuf>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            mode: SandboxMode::default(),
            network: false,
            limits: SandboxLimitsConfig::default(),
            engines: true,
            engine_read_paths: Vec::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

/// `sandbox.limits`：每条 shell 命令的资源上限（backlog E-15 第二步）。省略的项用默认值，写 0 表示不限。
///
/// ```yaml
/// sandbox:
///   limits: { processes: 256, memory_mib: 1024, file_size_mib: 1024, tmp_mib: 256 }
/// ```
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxLimitsConfig {
    /// 一条命令同时存在的进程和线程数。默认 256。
    #[serde(default)]
    pub processes: Option<u64>,
    /// 每个进程可写的内存，MiB。默认 1024。
    #[serde(default)]
    pub memory_mib: Option<u64>,
    /// 单个文件最大多少 MiB。默认 1024。
    #[serde(default)]
    pub file_size_mib: Option<u64>,
    /// 沙箱里 `/tmp` 的总大小，MiB。默认 256。
    #[serde(default)]
    pub tmp_mib: Option<u64>,
}

impl SandboxLimitsConfig {
    pub fn resolve(&self) -> ip_tools::CommandLimits {
        const MIB: u64 = 1024 * 1024;
        let d = ip_tools::CommandLimits::default();
        // 省略用默认值，0 不限。
        let pick = |v: Option<u64>, default: Option<u64>, unit: u64| match v {
            None => default,
            Some(0) => None,
            Some(n) => Some(n.saturating_mul(unit)),
        };
        ip_tools::CommandLimits {
            processes: pick(self.processes, d.processes, 1),
            memory: pick(self.memory_mib, d.memory, MIB),
            file_size: pick(self.file_size_mib, d.file_size, MIB),
            tmp_size: pick(self.tmp_mib, d.tmp_size, MIB),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxMode {
    /// 默认：bwrap 不可用时拒绝启动，而不是悄悄降级。
    #[default]
    Bubblewrap,
    /// macOS 上用系统自带的 sandbox-exec（D-73）：只能写工作目录，读不到用户目录和数据目录，默认断网；不限资源。
    Seatbelt,
    /// 不隔离，仅限开发机。
    None,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndpointConfig {
    pub base_url: String,
    /// 存放 API key 的环境变量名。key 本身不写进配置文件。
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub max_concurrency: Option<usize>,
    /// 协议：`chat_completions`（默认）或 `responses`。OpenAI 的推理模型带工具时只能用 `responses`。
    #[serde(default)]
    pub api: ip_models::WireApi,
    /// 只对 `responses` 生效：推理强度（`low`、`medium`、`high` 等），省略时用模型默认值。
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    /// 这个端点的模型能看图（D-51）：人发的图片附件交给模型。默认不能，图片只写一句说明。
    #[serde(default)]
    pub images: bool,
    /// 各模型的价格（美元 / 百万 token），用于岗位每日预算和费用显示。键是端点内的模型名。
    #[serde(default)]
    pub prices: BTreeMap<String, ip_models::Price>,
}

/// `channels` 下的一项（D-16）。
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChannelConfig {
    Slack(SlackChannelConfig),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlackChannelConfig {
    /// 存放机器人令牌（`xoxb-`）的环境变量名。
    pub bot_token_env: String,
    /// 存放应用级令牌（`xapp-`，Socket Mode 用）的环境变量名。
    pub app_token_env: String,
    #[serde(default)]
    pub allow: AllowConfig,
    /// `requester`（默认）、`anyone`，或用户 id 列表。
    #[serde(default)]
    pub approvers: ApproversConfig,
    /// 这个渠道的消息都交给固定员工，不走路由。
    #[serde(default)]
    pub agent: Option<String>,
    /// Slack Web API 地址，默认 `https://slack.com/api`。一般不用改。
    #[serde(default)]
    pub api_url: Option<String>,
}

/// 只接名单里的用户和频道；都省略表示不限。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllowConfig {
    #[serde(default)]
    pub users: Vec<String>,
    #[serde(default)]
    pub channels: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum ApproversConfig {
    /// `requester` 或 `anyone`。
    Rule(String),
    /// 只有这些用户 id 能点。
    Users(Vec<String>),
}

impl Default for ApproversConfig {
    fn default() -> Self {
        Self::Rule("requester".into())
    }
}

impl ApproversConfig {
    pub fn to_rule(&self) -> Option<crate::channels::Approvers> {
        use crate::channels::Approvers;
        match self {
            Self::Rule(r) if r == "requester" => Some(Approvers::Requester),
            Self::Rule(r) if r == "anyone" => Some(Approvers::Anyone),
            Self::Rule(_) => None,
            Self::Users(ids) => Some(Approvers::Only(ids.clone())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentConfig {
    pub id: String,
    pub role: String,
    pub name: String,
    /// 是否给这个员工 shell 和文件工具。
    #[serde(default = "yes")]
    pub tools: bool,
    /// 工作目录：员工的 shell 和文件工具只能碰这个目录。不写时用 `<data_dir>/workspaces/<id>`；
    /// 运维测试这类岗位指向要维护的项目。相对路径以配置文件所在目录为准，目录必须已存在。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    /// App 星图上用哪种天体画他（`mercury`…`neptune`、`star`，D-42）；不写时 App 按 id 挑。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub celestial_style: Option<String>,
    /// 组长麾下的执行小兵（D-50）：归哪位组长管，要和组长同一个岗位。下面几项只有小兵能写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<String>,
    /// `persistent`（默认）或 `ephemeral`。
    #[serde(default)]
    pub lifecycle: ip_core::Lifecycle,
    /// 专项职责，写进小兵的系统提示词。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specialty: Option<String>,
    /// 石雕形态：crescent、starlet、comet、cloud。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charm_style: Option<String>,
    /// 石雕材质：stone、gold。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charm_tone: Option<String>,
    /// 换掉岗位的默认模型，写法和岗位的一样（`<端点>/<模型>`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

fn yes() -> bool {
    true
}

impl AgentConfig {
    pub fn agent(&self) -> Agent {
        Agent {
            id: self.id.as_str().into(),
            role: self.role.as_str().into(),
            name: self.name.clone(),
            celestial_style: self.celestial_style.clone(),
            lead: self.lead.as_deref().map(AgentId::from),
            lifecycle: self.lifecycle,
            specialty: self.specialty.clone(),
            charm_style: self.charm_style.clone(),
            charm_tone: self.charm_tone.clone(),
            model: self.model.clone(),
            // 只读的能力（D-53）由运行时启动员工时按实际填。
            tools_enabled: false,
            engine_kind: None,
            mcp_servers: Vec::new(),
        }
    }
}

/// 岗位的 `max_sub_agents` 最多能写多少（D-59）：再多一轮里就能拆出一堆小兵花钱。
pub const MAX_SUB_AGENTS_LIMIT: u32 = 10;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("读取配置文件 {0} 失败：{1}")]
    Read(PathBuf, std::io::Error),
    #[error("配置文件格式错误：{0}")]
    Parse(String),
    #[error("岗位定义错误：{0}")]
    Org(#[from] ip_core::OrgError),
    #[error("数字员工 id `{0}` 只能包含字母、数字、`-` 和 `_`")]
    BadAgentId(String),
    #[error("utc_offset `{0}` 应写成 +08:00 这样的格式")]
    BadUtcOffset(String),
    #[error("allowed_origins：{0}")]
    BadOrigin(String),
    #[error("push.contact `{0}` 要以 mailto: 或 https:// 开头")]
    BadPushContact(String),
    #[error(
        "push.hosts 里的 `{0}` 要是一个域名，比如 push.example.com（不带 https://、端口和路径，不能是 IP 或 localhost）"
    )]
    BadPushHost(String),
    #[error("数字员工 id `{0}` 重复")]
    DuplicateAgent(String),
    #[error(
        "数字员工 `{0}` 的 celestial_style `{1}` 不认识，只能是 mercury、venus、earth、mars、jupiter、saturn、uranus、neptune、star（太阳留给协调员）"
    )]
    BadCelestialStyle(String, String),
    #[error("数字员工 `{0}` 的岗位 `{1}` 不存在")]
    UnknownRole(String, String),
    #[error("小兵 `{0}`：{1}")]
    SubAgent(String, String),
    #[error("岗位 `{0}`：{1}")]
    RoleSubAgents(String, String),
    #[error("路由规则错误：{0}")]
    Router(#[from] ip_router::RouterError),
    #[error("MCP 服务器 `{0}` 限定的岗位 `{1}` 不存在")]
    McpRole(String, String),
    #[error("MCP 服务器 `{0}` 的配置不对：{1}")]
    McpServer(String, String),
    #[error("岗位 `{0}` 的模型 `{1}` 应写成 `<端点>/<模型>`，且端点要在 endpoints 里定义")]
    UnknownEndpoint(String, String),
    #[error("语义匹配的模型 `{0}` 应写成 `<端点>/<模型>`，且端点要在 endpoints 里定义")]
    UnknownSemanticEndpoint(String),
    #[error("数据源 `{0}` 限定的岗位 `{1}` 不存在")]
    DataRole(String, String),
    #[error("action_approvals.roles 里的岗位 `{0}` 不存在")]
    ActionApprovalRole(String),
    #[error("{0}")]
    ActionApproval(String),
    #[error("team_context.roles 里的岗位 `{0}` 不存在")]
    TeamContextRole(String),
    #[error("岗位 `{0}` 的团队上下文用的 MCP 服务器 `{1}` 不在 mcp_servers 里")]
    TeamContextServer(String, String),
    #[error(
        "MCP 服务器 `{0}` 带着岗位 `{1}` 的团队上下文令牌，要写 roles: [{1}]，只给这一个岗位用；\
         别的岗位用自己的令牌另配一项"
    )]
    TeamContextShared(String, String),
    #[error("team_context.budget_tokens 要在 100 到 200000 之间，现在是 {0}")]
    TeamContextBudget(u32),
    #[error("岗位 `{0}` 开了 share_memory，要写 team（TCMS 里的团队名，提议写进这个团队）")]
    ShareMemoryTeam(String),
    #[error("岗位 `{0}` 开了 share_memory，但没开岗位记忆（memory.enabled、memory.roles）")]
    ShareMemoryOff(String),
    #[error("模型 `{0}` 的价格无效（要是非负数）")]
    BadPrice(String),
    #[error("岗位 `{0}` 设了 budget_per_day_usd，但模型 `{1}` 没有在端点的 prices 里配置价格")]
    BudgetWithoutPrice(String, String),
    #[error("engines 里的岗位 `{0}` 不存在")]
    EngineRole(String),
    #[error("岗位 `{0}` 的引擎配置不对：{1}")]
    BadEngine(String, String),
    #[error("subscriptions.owner_ids 里的 `{0}` 要写成 `<渠道>:<用户 id>`，渠道要在 channels 里")]
    SubscriptionOwner(String),
    #[error(
        "岗位 `{0}` 的引擎用订阅（auth: subscription）：订阅不按 token 计价，不能写 price，\
         岗位也不能设 budget_per_day_usd"
    )]
    SubscriptionPrice(String),
    #[error("memory.roles 里的岗位 `{0}` 不存在")]
    MemoryRole(String),
    #[error("memory 里的模型 `{0}` 的端点没有定义，或缺少 `<端点>/` 前缀")]
    UnknownMemoryEndpoint(String),
    #[error("岗位 `{0}` 用外部引擎且设了 budget_per_day_usd，引擎配置里要写 price")]
    BudgetWithoutEnginePrice(String),
    #[error("岗位 `{0}` 的引擎价格无效（要是非负数）")]
    BadEnginePrice(String),
    #[error("数字员工 `{0}` 的岗位用外部引擎，需要工作目录，tools 不能设为 false")]
    EngineNeedsWorkspace(String),
    #[error("渠道名 `{0}` 只能包含字母、数字、`-` 和 `_`")]
    BadChannelName(String),
    #[error("渠道 `{0}` 的 approvers 只能是 requester、anyone 或用户 id 列表")]
    BadApprovers(String),
    #[error("渠道 `{0}` 指定的员工 `{1}` 不存在")]
    ChannelAgent(String, String),
    #[error(transparent)]
    Schedule(#[from] crate::schedule::ScheduleError),
    #[error("hub 和 node 不能同时写：一台主机要么是总控，要么是节点（不做级联）")]
    HubAndNode,
    #[error("node.hub_url：{0}")]
    BadHubUrl(String),
    #[error("hub.public_url：{0}")]
    BadHubPublicUrl(String),
    #[error("hub.name 不能为空，最多 40 个字")]
    BadHubName,
    #[error("hub.call_timeout_secs 要在 1 到 600 之间")]
    BadHubTimeout,
}

impl Config {
    /// 登录和 ip check 必须指向派活时使用的同一个目录。只有订阅 Codex
    /// 且有原生命令审批的岗位才需要独立登录，单配 MCP 规则仍用共享目录。
    pub fn codex_approval_home(&self, role: &str) -> Option<PathBuf> {
        use ip_engines::{AuthMode, CliKind, EngineConfig, subscription};
        let EngineConfig::Codex(c) = self.engines.get(role)? else {
            return None;
        };
        let rules = self.action_approvals.roles.get(&RoleId::from(role))?;
        if c.auth != AuthMode::Subscription || ip_engines::check_codex_rules(c.auth, rules).ok()?.is_empty() {
            return None;
        }
        let shared = subscription::dir(&self.data_dir, CliKind::Codex);
        Some(subscription::codex_approval_dir(&shared, role))
    }

    pub fn from_yaml(text: &str) -> Result<Self, ConfigError> {
        let config = Self::parse(text)?;
        config.validate()?;
        Ok(config)
    }

    /// 只读格式，不校验内容。
    pub(crate) fn parse(text: &str) -> Result<Self, ConfigError> {
        serde_saphyr::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))
    }

    /// 读取配置文件；`data_dir` 和数据源的 `path` 是相对路径时换算到配置文件所在目录。
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|e| ConfigError::Read(path.to_path_buf(), e))?;
        let mut config = Self::from_yaml(&text)?;
        config.resolve_paths(path.parent().unwrap_or(Path::new(".")));
        Ok(config)
    }

    /// 相对路径都从 `base` 算起。
    pub(crate) fn resolve_paths(&mut self, base: &Path) {
        for agent in &mut self.agents {
            if let Some(ws) = &mut agent.workspace
                && ws.is_relative()
            {
                *ws = base.join(&*ws);
            }
        }
        if self.data_dir.is_relative() {
            self.data_dir = base.join(&self.data_dir);
        }
        for source in self.data_sources.values_mut() {
            if source.path.is_relative() {
                source.path = base.join(&source.path);
            }
        }
    }

    /// 有 [`Config::default_model`] 时，把端点不在 `endpoints` 里的模型都换成它：用户换了提供商，或者导入的包写的是
    /// 别的端点时，照样能用（`docs/ip/desktop.md` 4.1）。用户自己选的模型一般没登记价格，算不了花费，用到这种模型的
    /// 岗位去掉每日预算，不因此起不来。只改生效的这一份，存下的岗位不动。返回去掉了预算的岗位。
    /// 没有默认模型时什么都不改。
    pub(crate) fn fall_back_to_default_model(&mut self) -> Vec<RoleId> {
        let Some(default) = self.default_model.clone() else {
            return Vec::new();
        };
        let endpoints: HashSet<String> = self.endpoints.keys().cloned().collect();
        let gone = |model: &str| !model.split_once('/').is_some_and(|(ep, _)| endpoints.contains(ep));
        for role in &mut self.roles {
            if role.model.escalate.as_deref().is_some_and(gone) {
                role.model.escalate = None;
            }
            if gone(&role.model.default) {
                role.model.default.clone_from(&default);
            }
        }
        for agent in &mut self.agents {
            if agent.model.as_deref().is_some_and(gone) {
                agent.model = None;
            }
        }
        for model in [&mut self.memory.extract_model, &mut self.memory.consolidation_model] {
            if model.as_deref().is_some_and(gone) {
                *model = None;
            }
        }
        if let Some(semantic) = &mut self.router.semantic
            && gone(&semantic.model)
        {
            semantic.model = default;
        }
        let unpriced: Vec<RoleId> = self
            .roles
            .iter()
            .filter(|r| r.budget_per_day_usd.is_some() && !self.engines.contains_key(r.id.as_str()))
            .filter(|r| {
                let agents = self.agents.iter().filter(|a| a.role == r.id.as_str());
                std::iter::once(&r.model.default)
                    .chain(&r.model.escalate)
                    .chain(agents.filter_map(|a| a.model.as_ref()))
                    .any(|m| self.price(m).is_none())
            })
            .map(|r| r.id.clone())
            .collect();
        for role in self.roles.iter_mut().filter(|r| unpriced.contains(&r.id)) {
            role.budget_per_day_usd = None;
        }
        unpriced
    }

    /// 校验并编译路由规则。
    pub fn router(&self) -> Result<Router, ConfigError> {
        let agents: Vec<Agent> = self.agents.iter().map(AgentConfig::agent).collect();
        Ok(Router::new(self.router.clone(), &self.org(), &agents)?)
    }

    /// 校验并编译定时任务。
    /// `utc_offset` 换成分钟数；没写时是 0（UTC）。
    pub fn utc_offset_minutes(&self) -> Result<i64, ConfigError> {
        match &self.utc_offset {
            None => Ok(0),
            Some(text) => crate::schedule::parse_offset(text).ok_or_else(|| ConfigError::BadUtcOffset(text.clone())),
        }
    }

    pub fn schedules(&self) -> Result<crate::schedule::Schedules, ConfigError> {
        let agents: Vec<(String, String)> = self.agents.iter().map(|a| (a.id.clone(), a.role.clone())).collect();
        Ok(crate::schedule::Schedules::new(
            self.schedules.clone(),
            &self.org(),
            &agents,
        )?)
    }

    /// 完整模型名 `<端点>/<模型>` 的价格。
    pub fn price(&self, model: &str) -> Option<&ip_models::Price> {
        let (ep, m) = model.split_once('/')?;
        self.endpoints.get(ep)?.prices.get(m)
    }

    pub fn org(&self) -> OrgSpec {
        OrgSpec {
            roles: self.roles.clone(),
        }
    }

    /// 启动时的配置里真正会调到的端点：岗位（不含用外部引擎的）的默认和升级模型、员工单独换的模型、
    /// 记忆的提炼与合并模型、语义路由的模型。
    ///
    /// 本机运行环境（`docs/ip/local-runtime.md`）用它决定要等哪几个密钥：示例配置同时写了 OpenAI 和智谱两个端点，
    /// 只用其中一个的人不该因为另一个没 key 就起不来。没用到的端点缺 key 时 [`crate::App::from_config`] 只记一条警告。
    pub fn endpoints_in_use(&self) -> std::collections::BTreeSet<String> {
        let roles = self
            .roles
            .iter()
            .filter(|r| !self.engines.contains_key(r.id.as_str()))
            .flat_map(|r| std::iter::once(&r.model.default).chain(r.model.escalate.as_ref()));
        let agents = self.agents.iter().filter_map(|a| a.model.as_ref());
        let memory = [&self.memory.extract_model, &self.memory.consolidation_model]
            .into_iter()
            .flatten();
        let semantic = self.router.semantic.iter().map(|s| &s.model);
        roles
            .chain(agents)
            .chain(memory)
            .chain(semantic)
            .filter_map(|m| m.split_once('/').map(|(ep, _)| ep.to_string()))
            .filter(|ep| self.endpoints.contains_key(ep))
            .collect()
    }

    /// 启动时必须有值的环境变量：访问令牌、用到的端点的 API key（见 [`Config::endpoints_in_use`]），以及节点令牌（D-68）。
    pub fn required_env(&self) -> Vec<String> {
        let used = self.endpoints_in_use();
        let keys = self
            .endpoints
            .iter()
            .filter(|(name, _)| used.contains(*name))
            .filter_map(|(_, ep)| ep.api_key_env.clone());
        let node = self.node.iter().map(|n| n.token_env.clone());
        let mut out: Vec<String> = self.auth_token_env.iter().cloned().chain(keys).chain(node).collect();
        out.sort();
        out.dedup();
        out
    }

    /// 解析 `allowed_origins`。
    pub(crate) fn allowed_origins(&self) -> Result<Vec<crate::origin::Origin>, ConfigError> {
        self.allowed_origins
            .iter()
            .map(|o| crate::origin::Origin::parse(o).map_err(ConfigError::BadOrigin))
            .collect()
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let org = self.org();
        org.validate()?;
        let known_model = |model: &str| {
            model
                .split_once('/')
                .is_some_and(|(ep, m)| self.endpoints.contains_key(ep) && !m.is_empty())
        };
        for id in &self.subscriptions.owner_ids {
            let ok = id
                .split_once(':')
                .is_some_and(|(channel, user)| self.channels.contains_key(channel) && !user.trim().is_empty());
            if !ok {
                return Err(ConfigError::SubscriptionOwner(id.clone()));
            }
        }
        for (name, ep) in &self.endpoints {
            if let Some(model) = ep.prices.iter().find(|(_, p)| !p.valid()).map(|(m, _)| m) {
                return Err(ConfigError::BadPrice(format!("{name}/{model}")));
            }
        }
        for (role, engine) in &self.engines {
            let Some(r) = org.role(&RoleId::from(role.as_str())) else {
                return Err(ConfigError::EngineRole(role.clone()));
            };
            engine.validate().map_err(|e| ConfigError::BadEngine(role.clone(), e))?;
            if engine.auth() == ip_engines::AuthMode::Subscription
                && (engine.price().is_some() || r.budget_per_day_usd.is_some())
            {
                return Err(ConfigError::SubscriptionPrice(role.clone()));
            }
            match engine.price() {
                Some(p) if !p.valid() => return Err(ConfigError::BadEnginePrice(role.clone())),
                None if r.budget_per_day_usd.is_some() => {
                    return Err(ConfigError::BudgetWithoutEnginePrice(role.clone()));
                }
                _ => {}
            }
        }
        // 用外部引擎的岗位不调 `model` 里的模型，不检查它。
        for role in self.roles.iter().filter(|r| !self.engines.contains_key(r.id.as_str())) {
            for model in std::iter::once(&role.model.default).chain(role.model.escalate.as_ref()) {
                if !known_model(model) {
                    return Err(ConfigError::UnknownEndpoint(role.id.to_string(), model.clone()));
                }
                // 设了预算就必须能算钱，否则预算形同虚设。
                if role.budget_per_day_usd.is_some() && self.price(model).is_none() {
                    return Err(ConfigError::BudgetWithoutPrice(role.id.to_string(), model.clone()));
                }
            }
        }
        if let Some(role) = self.memory.roles.iter().find(|r| org.role(r).is_none()) {
            return Err(ConfigError::MemoryRole(role.to_string()));
        }
        let memory_models = [&self.memory.extract_model, &self.memory.consolidation_model];
        if let Some(model) = memory_models.into_iter().flatten().find(|m| !known_model(m)) {
            return Err(ConfigError::UnknownMemoryEndpoint(model.clone()));
        }
        self.schedules()?;
        self.utc_offset_minutes()?;
        self.allowed_origins()?;
        if let Some(contact) = &self.push.contact
            && !(contact.starts_with("mailto:") || contact.starts_with("https://"))
        {
            return Err(ConfigError::BadPushContact(contact.clone()));
        }
        if let Some(host) = self.push.hosts.iter().find(|h| !push_host_ok(h)) {
            return Err(ConfigError::BadPushHost(host.clone()));
        }
        if let Some(sem) = &self.router.semantic
            && !known_model(&sem.model)
        {
            return Err(ConfigError::UnknownSemanticEndpoint(sem.model.clone()));
        }
        let mut seen = HashSet::new();
        for a in &self.agents {
            let ok = !a.id.is_empty() && a.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !ok {
                return Err(ConfigError::BadAgentId(a.id.clone()));
            }
            if !seen.insert(a.id.as_str()) {
                return Err(ConfigError::DuplicateAgent(a.id.clone()));
            }
            if org.role(&RoleId::from(a.role.as_str())).is_none() {
                return Err(ConfigError::UnknownRole(a.id.clone(), a.role.clone()));
            }
            if !a.tools && self.engines.contains_key(&a.role) {
                return Err(ConfigError::EngineNeedsWorkspace(a.id.clone()));
            }
            if let Some(style) = &a.celestial_style
                && !ip_core::celestial_style_ok(style)
            {
                return Err(ConfigError::BadCelestialStyle(a.id.clone(), style.clone()));
            }
        }
        self.validate_sub_agents(&org, &known_model)?;
        for (name, channel) in &self.channels {
            // 渠道名会出现在 `<渠道>:<用户 id>` 里（路由规则 from、审批记录），不能含冒号。
            let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !ok {
                return Err(ConfigError::BadChannelName(name.clone()));
            }
            let ChannelConfig::Slack(slack) = channel;
            if slack.approvers.to_rule().is_none() {
                return Err(ConfigError::BadApprovers(name.clone()));
            }
            if let Some(agent) = &slack.agent
                && !self.agents.iter().any(|a| &a.id == agent)
            {
                return Err(ConfigError::ChannelAgent(name.clone(), agent.clone()));
            }
        }
        for (name, server) in &self.mcp_servers {
            server
                .validate()
                .map_err(|reason| ConfigError::McpServer(name.clone(), reason))?;
            if let Some(r) = server.roles.iter().find(|r| org.role(r).is_none()) {
                return Err(ConfigError::McpRole(name.clone(), r.to_string()));
            }
        }
        for (name, source) in &self.data_sources {
            if let Some(r) = source.roles.iter().find(|r| org.role(r).is_none()) {
                return Err(ConfigError::DataRole(name.clone(), r.to_string()));
            }
        }
        self.validate_team_context()?;
        self.action_approvals.validate().map_err(ConfigError::ActionApproval)?;
        if let Some(r) = self.action_approvals.roles.keys().find(|r| org.role(r).is_none()) {
            return Err(ConfigError::ActionApprovalRole(r.to_string()));
        }
        // 用 Codex 的岗位：`codex.shell(…)` 要写成 Codex 能做到的命令前缀（D-67，backlog E-20）。
        for (role, rules) in &self.action_approvals.roles {
            if let Some(ip_engines::EngineConfig::Codex(c)) = self.engines.get(role.as_str()) {
                ip_engines::check_codex_rules(c.auth, rules)
                    .map_err(|e| ConfigError::ActionApproval(format!("action_approvals.roles.{role}：{e}")))?;
            }
        }
        self.router()?;
        self.validate_nodes()?;
        Ok(())
    }

    /// 总控和节点的设置（D-68）。
    fn validate_nodes(&self) -> Result<(), ConfigError> {
        if self.hub().is_some() && self.node.is_some() {
            return Err(ConfigError::HubAndNode);
        }
        if let Some(hub) = self.hub() {
            let name = hub.name.trim();
            if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
                return Err(ConfigError::BadHubName);
            }
            if let Some(url) = &hub.public_url {
                crate::node_wire::base_url(url).map_err(ConfigError::BadHubPublicUrl)?;
            }
            if hub.call_timeout_secs.is_some_and(|s| !(1..=600).contains(&s)) {
                return Err(ConfigError::BadHubTimeout);
            }
        }
        if let Some(node) = &self.node {
            crate::node_wire::base_url(&node.hub_url).map_err(ConfigError::BadHubUrl)?;
        }
        Ok(())
    }

    /// 团队上下文的令牌决定能看哪些范围，所以带着某个岗位令牌的 MCP 服务器只能给这个岗位用。
    /// 组长麾下的小兵（D-50）：只有两层，和组长同一个岗位，协调员不带小兵；小兵的几项只有小兵能写。
    fn validate_sub_agents(&self, org: &OrgSpec, known_model: &dyn Fn(&str) -> bool) -> Result<(), ConfigError> {
        let bad = |id: &str, why: String| Err(ConfigError::SubAgent(id.to_string(), why));
        // 临时小兵（D-59）：协调员不带小兵；上限 1 到 [`MAX_SUB_AGENTS_LIMIT`]。
        for r in &org.roles {
            let role_bad = |why: &str| Err(ConfigError::RoleSubAgents(r.id.to_string(), why.into()));
            if r.spawn_sub_agents && r.coordinator {
                return role_bad("协调员不带小兵，不能写 spawn_sub_agents");
            }
            if let Some(n) = r.max_sub_agents
                && !(1..=MAX_SUB_AGENTS_LIMIT).contains(&n)
            {
                return role_bad(&format!(
                    "max_sub_agents 要在 1 到 {MAX_SUB_AGENTS_LIMIT} 之间，现在是 {n}"
                ));
            }
        }
        for a in &self.agents {
            let Some(lead_id) = &a.lead else {
                let only = [
                    ("lifecycle", !a.lifecycle.is_persistent()),
                    ("specialty", a.specialty.is_some()),
                    ("charm_style", a.charm_style.is_some()),
                    ("charm_tone", a.charm_tone.is_some()),
                    ("model", a.model.is_some()),
                ];
                if let Some((field, _)) = only.iter().find(|(_, set)| *set) {
                    return bad(&a.id, format!("没写 lead 的不是小兵，不能写 {field}"));
                }
                continue;
            };
            let Some(lead) = self.agents.iter().find(|x| &x.id == lead_id) else {
                return bad(&a.id, format!("lead 指着的员工 `{lead_id}` 不存在"));
            };
            if lead.lead.is_some() {
                return bad(&a.id, format!("`{lead_id}` 自己是小兵，小兵不能再带小兵（只有两层）"));
            }
            if lead.role != a.role {
                return bad(&a.id, format!("岗位要和组长 `{lead_id}` 一样（`{}`）", lead.role));
            }
            if org
                .role(&RoleId::from(lead.role.as_str()))
                .is_some_and(|r| r.coordinator)
            {
                return bad(&a.id, "协调员不带小兵".into());
            }
            if let Some(style) = &a.charm_style
                && !ip_core::CHARM_STYLES.contains(&style.as_str())
            {
                return bad(
                    &a.id,
                    format!("charm_style `{style}` 不认识，只能是 crescent、starlet、comet、cloud"),
                );
            }
            if let Some(tone) = &a.charm_tone
                && !ip_core::CHARM_TONES.contains(&tone.as_str())
            {
                return bad(&a.id, format!("charm_tone `{tone}` 不认识，只能是 stone、gold"));
            }
            if let Some(model) = &a.model {
                if self.engines.contains_key(&a.role) {
                    return bad(&a.id, "岗位用外部引擎，不调 model 里的模型，不能换".into());
                }
                if !known_model(model) {
                    return bad(
                        &a.id,
                        format!("model `{model}` 应写成 `<端点>/<模型>`，且端点要在 endpoints 里定义"),
                    );
                }
                let budgeted = org
                    .role(&RoleId::from(a.role.as_str()))
                    .is_some_and(|r| r.budget_per_day_usd.is_some());
                if budgeted && self.price(model).is_none() {
                    return Err(ConfigError::BudgetWithoutPrice(a.role.clone(), model.clone()));
                }
            }
        }
        Ok(())
    }

    fn validate_team_context(&self) -> Result<(), ConfigError> {
        let team = &self.team_context;
        if !ip_runtime::team::BUDGET_RANGE.contains(&team.budget_tokens) {
            return Err(ConfigError::TeamContextBudget(team.budget_tokens));
        }
        let org = self.org();
        for (role, t) in &team.roles {
            if org.role(role).is_none() {
                return Err(ConfigError::TeamContextRole(role.to_string()));
            }
            let Some(server) = self.mcp_servers.get(&t.server) else {
                return Err(ConfigError::TeamContextServer(role.to_string(), t.server.clone()));
            };
            if server.roles.as_slice() != std::slice::from_ref(role) {
                return Err(ConfigError::TeamContextShared(t.server.clone(), role.to_string()));
            }
            if t.share_memory {
                if t.team.as_deref().is_none_or(str::is_empty) {
                    return Err(ConfigError::ShareMemoryTeam(role.to_string()));
                }
                if !self.memory.enabled_for(role) {
                    return Err(ConfigError::ShareMemoryOff(role.to_string()));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod required_env_tests {
    use super::Config;

    /// 只有岗位、员工、记忆、语义路由真正用到的端点要 key；示例里备用的端点没 key 也能启动（本机运行环境）。
    #[test]
    fn only_endpoints_in_use_need_keys() {
        let config = Config::from_yaml(
            r#"
auth_token_env: IP_TOKEN
endpoints:
  glm: { base_url: "https://glm.example", api_key_env: GLM_API_KEY }
  openai: { base_url: "https://openai.example", api_key_env: OPENAI_API_KEY }
  extract: { base_url: "https://x.example", api_key_env: EXTRACT_KEY }
  local: { base_url: "http://127.0.0.1:8000/v1" }
memory: { extract_model: extract/m }
roles:
  - { id: macro, description: 研报, model: { default: glm/glm-5.4 } }
  - { id: ops, description: 运维, model: { default: openai/gpt-6-luna } }
engines:
  ops: { kind: codex, command: codex, api_key_env: CODEX_KEY }
agents:
  - { id: macro-1, role: macro, name: 小宏 }
  - { id: ops-1, role: ops, name: 小维 }
"#,
        )
        .unwrap();
        config.validate().unwrap();
        // ops 用外部引擎，不调 openai 端点。
        let used: Vec<String> = config.endpoints_in_use().into_iter().collect();
        assert_eq!(used, ["extract", "glm"]);
        assert_eq!(config.required_env(), ["EXTRACT_KEY", "GLM_API_KEY", "IP_TOKEN"]);
    }
}

#[cfg(test)]
mod action_approval_tests {
    use super::Config;

    fn config(extra: &str) -> Result<Config, String> {
        Config::from_yaml(&format!(
            r#"
endpoints:
  glm: {{ base_url: "https://glm.example" }}
memory: {{ enabled: false }}
roles:
  - {{ id: ops, description: 运维, model: {{ default: glm/m }} }}
agents:
  - {{ id: ops-1, role: ops, name: 小维 }}
{extra}"#
        ))
        .and_then(|c| c.validate().map(|()| c))
        .map_err(|e| e.to_string())
    }

    /// 高危操作先问人（D-67）：岗位要存在，规则要写对，时限不能是 0。
    /// Windows 上不隔离就执行 shell 的开关只给 `ip eval`，配置文件里写了要报错。
    #[test]
    fn unisolated_shell_cannot_be_set_in_the_file() {
        assert!(!config("").unwrap().unisolated_shell);
        let e = config("unisolated_shell: true").unwrap_err();
        assert!(e.contains("unisolated_shell"), "{e}");
    }

    #[test]
    fn action_approvals_are_checked() {
        let ok = config("action_approvals: { timeout_secs: 600, roles: { ops: [\"shell(git push*)\", \"Bash\"] } }")
            .unwrap();
        assert_eq!(ok.action_approvals.timeout().as_secs(), 600);
        let e = config("action_approvals: { roles: { nobody: [shell] } }").unwrap_err();
        assert!(e.contains("nobody"), "{e}");
        let e = config("action_approvals: { roles: { ops: [\"shell(rm *\"] } }").unwrap_err();
        assert!(e.contains("括号"), "{e}");
        let e = config("action_approvals: { timeout_secs: 0 }").unwrap_err();
        assert!(e.contains("timeout_secs"), "{e}");
        // Codex 的两种登录方式都只支持命令前缀，不支持改文件审批。
        let codex = |auth: &str, rule: &str| {
            config(&format!(
                "engines: {{ ops: {{ kind: codex{auth} }} }}\naction_approvals: {{ roles: {{ ops: [\"{rule}\"] }} }}"
            ))
        };
        codex("", "codex.shell(git push*)").unwrap();
        codex("", "mcp__pay__*").unwrap();
        assert!(codex("", "codex.shell").unwrap_err().contains("命令前缀"));
        assert!(codex("", "codex.edit(deploy/*)").unwrap_err().contains("改工作目录"));
        let sub = codex(", auth: subscription", "codex.shell(git push*)").unwrap();
        assert!(sub.codex_approval_home("ops").is_some());
        assert!(sub.codex_approval_home("other").is_none());
        assert!(
            codex("", "codex.shell(git push*)")
                .unwrap()
                .codex_approval_home("ops")
                .is_none()
        );
        assert!(codex(", auth: subscription", "codex.edit(deploy/*)").is_err());
        assert!(codex(", auth: subscription", "codex.shell(git * push)").is_err());
        assert!(
            codex(", auth: subscription", "mcp__pay__*")
                .unwrap()
                .codex_approval_home("ops")
                .is_none()
        );
    }
}
