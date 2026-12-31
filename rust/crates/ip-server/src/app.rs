//! 由配置文件组装出运行中的服务：存储、模型端点、沙箱、数字员工。

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, bail};
use ip_core::{AgentId, OrgSpec, RoleId};
use ip_models::{ModelRegistry, OpenAiCompatible, OpenAiConfig};
use ip_router::{Router, RouterSpec};
use ip_runtime::{Runtime, RuntimeConfig};
use ip_store::Store;
use ip_tools::Sandbox;

use crate::config::Config;

/// 服务的共享状态，克隆开销很小。
#[derive(Clone)]
pub struct App {
    pub(crate) runtime: Runtime,
    /// 当前的组织：ip.yaml 加上控制台在线改过的（`org_admin.rs`，D-42）。在线改了整体替换。
    org: Arc<std::sync::RwLock<Arc<OrgSpec>>>,
    pub(crate) token: Option<Arc<str>>,
    /// 除同源外允许连 `/ws` 的来源（`ip.yaml` 的 `allowed_origins`）。
    pub(crate) allowed_origins: Arc<[crate::origin::Origin]>,
    /// 当前生效的路由规则；控制台保存后整体替换。
    router: Arc<std::sync::RwLock<Arc<Router>>>,
    /// 规则是否来自控制台保存（否则来自 ip.yaml）。
    pub(crate) rules_from_console: Arc<std::sync::atomic::AtomicBool>,
    /// 串行化规则和草案的读改写。
    pub(crate) rules_lock: Arc<tokio::sync::Mutex<()>>,
    /// 串行化星图轨道表的读改写（`star_map.rs`）。
    pub(crate) star_map_lock: Arc<tokio::sync::Mutex<()>>,
    pub(crate) mcp: Option<Arc<ip_mcp::McpHub>>,
    /// 服务关闭时置为 true，让 WebSocket 会话主动断开，否则优雅关闭会一直等长连接。
    pub(crate) closing: Arc<tokio::sync::watch::Sender<bool>>,
    /// 看员工报告变没变的后台任务启动过没有（`reports.rs`，D-52）。
    pub(crate) reports_watch: Arc<std::sync::atomic::AtomicBool>,
    /// 接上的外部渠道；关闭时先停掉它们。
    channels: Arc<tokio::sync::Mutex<Vec<crate::channels::ChannelHandle>>>,
    /// 定时任务表：ip.yaml 加上在线改过的（D-46）。在线改了整体替换，并叫醒调度循环。
    schedules: Arc<std::sync::RwLock<Arc<crate::schedule::Schedules>>>,
    pub(crate) schedules_changed: Arc<tokio::sync::Notify>,
    /// 有工作目录的员工和他们的工作目录，控制台从这里读报告（backlog F-4）。
    workspaces: Arc<std::sync::RwLock<Arc<std::collections::HashMap<ip_core::AgentId, std::path::PathBuf>>>>,
    /// 在线改组织要用的东西：ip.yaml 原样、控制台的改动、组装员工的材料。按 ip.yaml 启动时才有。
    pub(crate) org_admin: Option<Arc<crate::org_admin::OrgAdmin>>,
    /// 编好号、留着备补发的事件（`docs/ip/m2-spec.md` D-29）。转发任务在第一个 `/ws` 连接进来时启动。
    pub(crate) events: Arc<crate::events::EventLog>,
    /// 配对过的设备和设备令牌（backlog F-7）。
    pub(crate) devices: Arc<crate::devices::Devices>,
    /// 通知规则和各设备的通知设置（backlog F-9）。服务启动时（或第一个 `/ws` 连接进来时）启动规则任务。
    pub(crate) notifier: Arc<crate::notify::Notifier>,
    /// Web Push 的密钥和订阅（backlog F-10）。
    pub(crate) push: Arc<crate::webpush::WebPush>,
    /// 总控（D-68）：打开了 `hub:` 时才有。
    pub(crate) hub: Option<Arc<crate::hub::Hub>>,
    /// 节点连总控（D-68）：写了 `node:` 时才有，服务启动时（[`App::start_node_link`]）开始连。
    pub(crate) node_link: Option<Arc<crate::node_link::NodeLink>>,
    /// 导入 I.P. 包（`docs/ip/desktop.md` 5.4）。只有桌面版有，`ip serve` 没有。
    pub(crate) pack: Option<Arc<crate::pack::Importer>>,
    /// ToB 管理员指定的只读导出来源，不开放导入，也不改变员工的 TCMS 权限。
    pub(crate) export_context: Option<Arc<std::path::Path>>,
    /// 数据目录（`data_dir`）：节点状态里的磁盘量它所在的文件系统（D-68 第 2 步）。不按配置启动时用当前目录。
    pub(crate) data_dir: Option<Arc<std::path::Path>>,
    /// 编在同一个进程里的团队上下文和它的审核页，只有 `ip desktop` 有（`docs/ip/desktop.md` 8.2、8.3）。
    pub(crate) team: Option<Arc<crate::desktop::Team>>,
    /// 接上的外部工具，“工具”页用，只有 `ip desktop` 有（`docs/ip/desktop.md` 7.3）。
    pub(crate) tools: Option<Arc<crate::desktop::Tools>>,
}

/// 组装服务时，`ip serve` 和 `ip desktop` 不一样的部分。
pub(crate) struct Host {
    pub token: Option<String>,
    pub store: Store,
    pub sandbox: Sandbox,
    /// ip.yaml 加上控制台改过的，已经校验过。
    pub effective: Config,
    pub overlay: crate::org_admin::Overlay,
    /// 只有桌面版有：编在进程里的团队上下文。有它时 shell 的硬规则也打开（`docs/ip/desktop.md` 6.2）。
    pub team: Option<Arc<crate::desktop::Team>>,
    /// 只有桌面版有：ip.yaml 里的和用户在“工具”页接的 MCP 服务器。有它时服务器都在后台连，不等它们。
    pub tools: Option<crate::desktop::Tools>,
}

impl App {
    /// 测试和嵌入使用：直接给出运行时。
    pub fn new(runtime: Runtime, org: OrgSpec, token: Option<String>) -> Self {
        let (closing, _) = tokio::sync::watch::channel(false);
        let store = runtime.store().clone();
        Self {
            runtime,
            org: Arc::new(std::sync::RwLock::new(Arc::new(org))),
            token: token.map(Arc::from),
            allowed_origins: Arc::new([]),
            router: Arc::new(std::sync::RwLock::new(Arc::new(
                Router::new(RouterSpec::default(), &OrgSpec::default(), &[]).expect("空规则总是合法"),
            ))),
            rules_from_console: Arc::default(),
            rules_lock: Arc::default(),
            star_map_lock: Arc::default(),
            mcp: None,
            closing: Arc::new(closing),
            reports_watch: Arc::default(),
            channels: Arc::default(),
            schedules: Arc::default(),
            schedules_changed: Arc::default(),
            workspaces: Arc::default(),
            org_admin: None,
            events: Arc::default(),
            devices: Arc::new(crate::devices::Devices::new(store.clone())),
            notifier: Arc::new(crate::notify::Notifier::new(store.clone())),
            push: Arc::new(crate::webpush::WebPush::new(store, None)),
            hub: None,
            node_link: None,
            pack: None,
            export_context: None,
            data_dir: None,
            team: None,
            tools: None,
        }
    }

    /// 打开总控（D-68）。测试和嵌入使用；按配置启动时由 [`App::from_config`] 打开。
    #[must_use]
    pub fn with_hub(mut self, hub: crate::hub::Hub) -> Self {
        self.hub = Some(Arc::new(hub));
        self
    }

    /// 作为节点连到总控（D-68）。还要调用 [`App::start_node_link`] 才会开始连。
    #[must_use]
    pub fn with_node_link(mut self, link: crate::node_link::NodeLink) -> Self {
        self.node_link = Some(Arc::new(link));
        self
    }

    /// 允许已认证的管理员把本机可读的团队上下文当前快照加入 I.P. 包。
    #[must_use]
    pub fn with_export_context(mut self, repo: std::path::PathBuf) -> Self {
        self.export_context = Some(repo.into());
        self
    }

    /// 打开导入 I.P. 包的接口（桌面版启动时调）。
    #[must_use]
    pub fn with_pack_import(mut self, importer: crate::pack::Importer) -> Self {
        self.pack = Some(Arc::new(importer));
        self
    }

    /// 写了 `node:` 时开始连总控，服务关闭时停下。
    pub fn start_node_link(&self) {
        if let Some(link) = &self.node_link {
            crate::node_link::spawn(self.clone(), link.clone());
        }
    }

    /// 打开了总控时，每 15 秒取一次总控自己的 CPU、内存、磁盘，推给控制台（D-68 第 2 步），服务关闭时停下。
    pub fn start_hub_status(&self) {
        if let Some(hub) = &self.hub {
            crate::hub::spawn_local_status(hub.clone(), self.disk_path(), self.closing.subscribe());
        }
    }

    /// 节点状态里的磁盘量哪个目录所在的文件系统。
    pub(crate) fn disk_path(&self) -> std::path::PathBuf {
        self.data_dir
            .as_deref()
            .map_or_else(|| std::path::PathBuf::from("."), std::path::Path::to_path_buf)
    }

    /// 除同源外还允许这些来源连 `/ws`。
    #[must_use]
    pub fn with_allowed_origins(mut self, origins: Vec<crate::origin::Origin>) -> Self {
        self.allowed_origins = origins.into();
        self
    }

    /// 告诉服务各员工的工作目录，控制台才能读他们写的报告。
    #[must_use]
    pub fn with_workspaces(
        mut self,
        workspaces: std::collections::HashMap<ip_core::AgentId, std::path::PathBuf>,
    ) -> Self {
        self.workspaces = Arc::new(std::sync::RwLock::new(Arc::new(workspaces)));
        self
    }

    /// 当前的组织。
    pub(crate) fn org(&self) -> Arc<OrgSpec> {
        self.org.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub(crate) fn set_org(&self, org: OrgSpec) {
        *self.org.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(org);
    }

    /// 有工作目录的员工和他们的工作目录。
    pub(crate) fn workspaces(&self) -> Arc<std::collections::HashMap<ip_core::AgentId, std::path::PathBuf>> {
        self.workspaces.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub(crate) fn set_workspaces(&self, workspaces: std::collections::HashMap<ip_core::AgentId, std::path::PathBuf>) {
        *self.workspaces.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(workspaces);
    }

    /// 换上定时任务（还要调用 [`App::start_schedules`] 才会到点运行）。
    #[must_use]
    pub fn with_schedules(mut self, schedules: crate::schedule::Schedules) -> Self {
        self.schedules = Arc::new(std::sync::RwLock::new(Arc::new(schedules)));
        self
    }

    /// 现在的定时任务表。
    pub(crate) fn schedules(&self) -> Arc<crate::schedule::Schedules> {
        self.schedules.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// 换上新的定时任务表（在线改过，D-46）：带上还在的定时任务的上次运行记录，叫醒调度循环按新表重算。
    pub(crate) fn set_schedules(&self, schedules: crate::schedule::Schedules) {
        schedules.carry_last_from(&self.schedules());
        *self.schedules.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(schedules);
        self.schedules_changed.notify_one();
    }

    /// 启动通知规则和 Web Push：页面都关着时也要推（backlog F-10）。
    /// 作为节点连着总控时（D-68 第 3 步）不自己发 Web Push：通知转给总控，由总控推，免得手机收两遍。
    pub fn start_notifications(&self) {
        self.notifier.start(self.runtime.clone());
        if self.node_link.is_none() {
            self.push.start(&self.notifier);
        }
        crate::reports::start_watch(self);
    }

    /// 启动定时任务的后台调度，服务关闭时停止。
    pub fn start_schedules(&self) {
        crate::schedule::spawn(self.clone());
    }

    /// 启动岗位记忆的后台提炼和合并（`docs/ip/context-memory-design.md` 5.3、5.4）。没开记忆时什么都不做，服务关闭时停止。
    /// 启动后先跑一轮，之后每隔 `memory.interval_minutes` 跑一轮；每轮先提炼再合并，再把新一版岗位记忆里
    /// 对整个团队都成立的提给团队上下文（开了 `share_memory` 的岗位，`docs/ip/team-context.md` 第 8 节）。
    pub fn start_memory(&self) {
        let Some(interval) = self.runtime.memory_interval() else {
            return;
        };
        let runtime = self.runtime.clone();
        let mcp = self.mcp.clone();
        let mut closing = self.closing.subscribe();
        tokio::spawn(async move {
            loop {
                match runtime.memory_pass(ip_core::now_ms()).await {
                    Ok(report) if report != ip_runtime::memory::extract::PassReport::default() => {
                        tracing::info!(
                            extracted = report.extracted,
                            empty = report.empty,
                            failed = report.failed,
                            skipped_budget = report.skipped_budget,
                            "记忆提炼跑了一轮"
                        );
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "记忆提炼这一轮出错，下一轮再试"),
                }
                match runtime.memory_consolidate(ip_core::now_ms()).await {
                    Ok(report) if report != ip_runtime::memory::consolidate::ConsolidateReport::default() => {
                        tracing::info!(
                            consolidated = report.consolidated,
                            failed = report.failed,
                            skipped_budget = report.skipped_budget,
                            "记忆合并跑了一轮"
                        );
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "记忆合并这一轮出错，下一轮再试"),
                }
                match runtime.memory_share(mcp.as_deref(), ip_core::now_ms()).await {
                    Ok(report) if report != ip_runtime::memory::share::ShareReport::default() => {
                        tracing::info!(
                            checked = report.checked,
                            proposed = report.proposed,
                            failed = report.failed,
                            skipped_budget = report.skipped_budget,
                            "把岗位记忆提给团队上下文跑了一轮"
                        );
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "把岗位记忆提给团队上下文这一轮出错，下一轮再试"),
                }
                tokio::select! {
                    () = tokio::time::sleep(interval) => {}
                    _ = closing.wait_for(|c| *c) => return,
                }
            }
        });
    }

    /// 换上路由规则。
    #[must_use]
    pub fn with_router(self, router: Router) -> Self {
        self.set_router(router);
        self
    }

    /// 当前生效的路由规则。
    pub fn router(&self) -> Arc<Router> {
        self.router.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub(crate) fn set_router(&self, router: Router) {
        *self.router.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(router);
    }

    /// 开始监听以后启动后台的活：定时任务、记忆提炼、通知。
    pub(crate) fn start_background(&self) {
        self.start_schedules();
        self.start_memory();
        self.start_notifications();
    }

    /// 停掉外部渠道和员工，再关闭 MCP 连接。
    pub async fn shutdown(&self) {
        for handle in self.channels.lock().await.drain(..) {
            handle.stop().await;
        }
        self.runtime.shutdown().await;
        if let Some(hub) = &self.mcp {
            hub.shutdown().await;
        }
    }

    /// 通知所有 WebSocket 会话断开。
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    pub fn requires_token(&self) -> bool {
        self.token.is_some()
    }

    /// 按配置启动全部数字员工。密钥从环境变量读取，缺失时报错退出。
    pub async fn from_config(config: &Config) -> anyhow::Result<Self> {
        let token = match &config.auth_token_env {
            Some(var) => Some(env(var).with_context(|| "auth_token_env 指定的访问令牌")?),
            None => None,
        };
        std::fs::create_dir_all(&config.data_dir)
            .with_context(|| format!("创建数据目录 {}", config.data_dir.display()))?;
        let db = config
            .database
            .resolve(&|var| std::env::var(var).ok())
            .map_err(anyhow::Error::msg)?;
        let models = models(config)?;
        let store = Store::connect(&db).await.context("连接数据库")?;
        let sandbox = crate::sandbox_setup::tool_sandbox(config)
            .await
            .with_context(|| format!("工具沙箱不可用。{}", crate::sandbox_setup::SANDBOX_HELP))?;
        // 控制台在线改过的组织（D-42）：合并到 ip.yaml 上，整份校验通过才用。
        let overlay = crate::org_admin::load(&store).await;
        let (effective, overlay) = crate::org_admin::merge_at_startup(config, overlay);
        let host = Host {
            token,
            store,
            sandbox,
            effective,
            overlay,
            team: None,
            tools: None,
        };
        Self::assemble(config, models, host).await
    }

    /// 起好存储和沙箱以后的部分，`ip serve` 和 `ip desktop` 共用。`config` 是 ip.yaml 原样。
    pub(crate) async fn assemble(config: &Config, models: ModelRegistry, host: Host) -> anyhow::Result<Self> {
        let Host {
            token,
            store,
            sandbox,
            effective,
            overlay,
            team,
            tools,
        } = host;
        let allowed_origins = config.allowed_origins()?;
        match &sandbox {
            Sandbox::None if team.is_some() => tracing::warn!("没有可用的隔离：数字员工的每条 shell 命令都先问人"),
            Sandbox::None => tracing::warn!("{}", crate::sandbox_setup::no_sandbox_warning(config)),
            _ => {
                for missing in sandbox.missing_limits() {
                    tracing::warn!("工具沙箱：{missing}");
                }
                if let Some(limits) = sandbox.limits().describe() {
                    tracing::info!("工具沙箱每条命令的资源上限：{limits}");
                }
            }
        }
        // 外层是后加的一层（D-73）：起不来时不拒绝启动（升级前能跑的部署照样能跑），只记错误，`ip check` 报失败。
        let jail = match crate::sandbox_setup::engine_jail(config).await {
            Ok(jail) => jail,
            Err(e) => {
                tracing::error!(
                    "外部引擎的外层沙箱起不来，引擎进程不包外层：{e}。确认后可在配置里写 sandbox: {{ engines: false }}"
                );
                ip_tools::EngineJail::None
            }
        };
        // 外层里起不来 bwrap 时，Codex、Claude Code 自己的沙箱会失败、引擎执行的命令全都跑不了。
        // 引擎自己的沙箱管的是命令，比外层要紧，这时不包外层（D-73）。
        let jail = match jail.nested_problem() {
            Some(problem) => {
                tracing::warn!("外部引擎的外层沙箱里起不来引擎自己的沙箱（bubblewrap），这次不包外层：{problem}");
                ip_tools::EngineJail::None
            }
            None => jail,
        };
        if !config.engines.is_empty() && !jail.is_isolated() {
            tracing::warn!("外部引擎的进程没有外层沙箱，只靠引擎自己的沙箱");
        }

        let mut rc = RuntimeConfig {
            org_prompt: effective.org_prompt.clone(),
            memory: effective.memory.clone(),
            team_context: effective.team_context.clone(),
            team_local: team.as_ref().map(crate::desktop::Team::backend),
            action_approvals: effective.action_approvals.clone(),
            // 桌面版的硬规则（`docs/ip/desktop.md` 6.2）和“没有隔离也执行 shell”绑在一起：后者开了前者一定开。
            shell_guard: team.is_some(),
            utc_offset_minutes: effective.utc_offset_minutes()?,
            ..RuntimeConfig::default()
        };
        if let Some(n) = config.max_steps {
            rc.max_steps = n;
        }
        if let Some(n) = config.context_budget_chars {
            rc.context_budget_chars = n;
        }
        let servers = tools.as_ref().map_or(&config.mcp_servers, |t| t.all());
        let mcp = if servers.is_empty() {
            None
        } else {
            tracing::warn!("MCP 服务器以子进程运行，不在工具沙箱里，权限等同本服务");
            let env: ip_mcp::EnvFn = Arc::new(|var: &str| std::env::var(var).ok());
            let policy = ip_mcp::Reconnect::default();
            Some(if tools.is_some() {
                ip_mcp::McpHub::connect_in_background(servers, env, policy)?
            } else {
                let hub = Arc::new(ip_mcp::McpHub::connect(servers).await?);
                // 没连上的在后台重连（默认 5 次）；连上后员工的下一步就能用它的工具。
                hub.spawn_reconnect(servers, env, policy);
                hub
            })
        };
        let data = if config.data_sources.is_empty() {
            None
        } else {
            Some(Arc::new(ip_data::DataHub::open(
                &config.data_sources,
                std::path::Path::new("."),
            )?))
        };
        let mut engines: BTreeMap<String, Arc<dyn ip_runtime::engine::Engine>> = BTreeMap::new();
        for (role, ec) in &config.engines {
            let auth = match ec.auth() {
                ip_engines::AuthMode::ApiKey => ip_engines::Auth::ApiKey(match ec.api_key_env() {
                    Some(var) => Some(env(var).with_context(|| format!("岗位 {role} 的引擎 API key"))?),
                    None => None,
                }),
                // 订阅目录里的凭据由官方 CLI 自己读，这里只建目录、不读（D-64）。没登录时到派活才报错。
                ip_engines::AuthMode::Subscription => {
                    let dir = ip_engines::subscription::dir(&config.data_dir, ec.cli_kind());
                    // 命令审批岗位在派活时准备独立目录，不创建或修改共享登录。
                    if config.codex_approval_home(role).is_none() {
                        ip_engines::subscription::prepare(&dir, ec.cli_kind())
                            .with_context(|| format!("创建订阅目录 {}", dir.display()))?;
                    }
                    ip_engines::Auth::Subscription(ip_engines::Subscription {
                        dir,
                        owners: config.subscriptions.owner_ids.clone(),
                    })
                }
            };
            let home_root = config.data_dir.join("engines");
            let engine: Arc<dyn ip_runtime::engine::Engine> = match ec {
                ip_engines::EngineConfig::Codex(c) => {
                    // 配置校验时已经查过规则写得对（D-67，backlog E-20）。
                    let rules = config
                        .action_approvals
                        .roles
                        .get(&ip_core::RoleId::from(role.as_str()))
                        .cloned()
                        .unwrap_or_default();
                    ip_engines::CodexEngine::asking(c.clone(), auth, home_root, jail.clone(), &rules)
                        .map_err(|e| anyhow::anyhow!("岗位 {role} 的 Codex：{e}"))?
                }
                ip_engines::EngineConfig::ClaudeCode(c) => {
                    ip_engines::ClaudeCodeEngine::jailed(c.clone(), auth, home_root, jail.clone())
                }
                ip_engines::EngineConfig::Antigravity(c) => {
                    ip_engines::AntigravityEngine::jailed(c.clone(), auth, home_root, jail.clone())
                }
            };
            tracing::info!(role = %role, engine = ec.label(), subscription = ec.auth() == ip_engines::AuthMode::Subscription, "岗位使用外部引擎");
            engines.insert(role.clone(), engine);
        }
        let factory = crate::org_admin::AgentFactory {
            data_dir: config.data_dir.clone(),
            sandbox: sandbox.clone(),
            unisolated_shell: config.unisolated_shell || team.is_some(),
            mcp: mcp.clone(),
            data: data.clone(),
            engines,
        };
        let org = effective.org();
        let runtime = Runtime::new(store, models, rc);
        // 上次进程留下的高危操作卡片：等它的那一轮已经不在了，按拒绝结掉（D-67）。
        match runtime.expire_stale_actions().await {
            Ok(0) => {}
            Ok(n) => tracing::info!(n, "上次留下的高危操作卡片已按拒绝结掉"),
            Err(e) => tracing::warn!(error = %e, "没能结掉上次留下的高危操作卡片"),
        }
        for role in &org.roles {
            runtime.add_role(role.clone());
        }
        let mut workspaces = std::collections::HashMap::new();
        for a in &effective.agents {
            let Some(role) = org.role(&RoleId::from(a.role.as_str())) else {
                bail!("数字员工 {} 的岗位 {} 不存在", a.id, a.role);
            };
            let (setup, workspace) = factory.setup(a, role, &effective.agents)?;
            if let Some(ws) = workspace {
                workspaces.insert(ip_core::AgentId::from(a.id.as_str()), ws);
            }
            runtime.spawn_agent(setup)?;
        }
        tracing::info!(
            agents = effective.agents.len(),
            roles = effective.roles.len(),
            "组织已启动"
        );
        let router = effective.router()?;
        let mut app = Self::new(runtime, org, token)
            .with_allowed_origins(allowed_origins)
            .with_router(router)
            .with_schedules(effective.schedules()?)
            .with_workspaces(workspaces);
        app.mcp = mcp;
        app.team = team;
        app.tools = tools.map(Arc::new);
        app.data_dir = Some(Arc::from(config.data_dir.as_path()));
        app.org_admin = Some(Arc::new(crate::org_admin::OrgAdmin {
            base: config.clone(),
            factory,
            overlay: tokio::sync::Mutex::new(overlay),
        }));
        app.devices
            .load()
            .await
            .map_err(anyhow::Error::msg)
            .context("读设备列表")?;
        app.notifier
            .load()
            .await
            .map_err(anyhow::Error::msg)
            .context("读通知设置")?;
        app.push = Arc::new(
            crate::webpush::WebPush::new(app.runtime.store().clone(), config.push.contact.clone())
                .with_hosts(&config.push.hosts),
        );
        app.push
            .load()
            .await
            .map_err(anyhow::Error::msg)
            .context("读推送订阅和 VAPID 密钥")?;
        crate::rules::load_saved(&app).await;
        crate::star_map::load_importance(&app).await;
        for (name, channel) in &config.channels {
            let crate::config::ChannelConfig::Slack(slack) = channel;
            let (channel, settings) = slack_channel(name, slack, env)?;
            let handle = crate::channels::start(&app, channel, settings)
                .await
                .map_err(|e| anyhow::anyhow!("接入渠道 {name} 失败：{e}"))?;
            tracing::info!(channel = %name, "Slack 渠道已接入");
            app.channels.lock().await.push(handle);
        }
        crate::schedule::load_last(&app).await;
        // 多节点（D-68）：总控读节点表；节点读令牌，服务启动后再连总控。
        if let Some(hub) = config.hub() {
            let hub = crate::hub::Hub::new(app.runtime.store().clone(), hub);
            hub.load().await.map_err(anyhow::Error::msg).context("读节点表")?;
            app.hub = Some(Arc::new(hub));
        }
        if let Some(node) = &config.node {
            let token = env(&node.token_env).with_context(|| "node.token_env 指定的节点令牌")?;
            app.node_link = Some(Arc::new(crate::node_link::NodeLink {
                config: node.clone(),
                token,
            }));
        }
        // 组长派的临时小兵（D-59）走在线改组织；运行时关停时放掉这份。
        app.runtime
            .set_sub_agent_host(Some(Arc::new(crate::org_admin::SubAgentHost(app.clone()))));
        Ok(app)
    }
}

/// 按 `endpoints` 建模型端点，key 从环境变量读。
pub(crate) fn models(config: &Config) -> anyhow::Result<ModelRegistry> {
    let mut models = ModelRegistry::new();
    let in_use = config.endpoints_in_use();
    for (name, ep) in &config.endpoints {
        let mut oc = OpenAiConfig::new(&ep.base_url);
        if let Some(var) = &ep.api_key_env {
            match env(var) {
                Ok(key) => oc.api_key = Some(key),
                // 启动配置里没有岗位用它（比如示例里备用的 OpenAI 端点）：照样登记，不带 key，
                // 以后在控制台把岗位换到它上面时，调用会被服务商以 401 拒绝，错误写进那一轮。
                Err(_) if !in_use.contains(name) => {
                    tracing::warn!("端点 {name} 没有 API key（环境变量 {var} 未设置），现在没有岗位用它");
                }
                Err(e) => return Err(e.context(format!("端点 {name} 的 API key"))),
            }
        }
        if let Some(n) = ep.max_concurrency {
            oc.max_concurrency = n.max(1);
        }
        oc.api = ep.api;
        oc.reasoning_effort = ep.reasoning_effort.clone();
        oc.images = ep.images;
        let client = OpenAiCompatible::new(oc).with_context(|| format!("创建端点 {name}"))?;
        models.insert(name.clone(), Arc::new(client));
        for (model, price) in &ep.prices {
            models.set_price(format!("{name}/{model}"), *price);
        }
    }
    Ok(models)
}

/// 按配置建 Slack 渠道和它的接入设置。`env` 读环境变量（测试里可以换掉）。
pub(crate) fn slack_channel(
    name: &str,
    config: &crate::config::SlackChannelConfig,
    env: impl Fn(&str) -> anyhow::Result<String>,
) -> anyhow::Result<(
    Arc<ip_connectors::slack::SlackChannel>,
    crate::channels::ChannelSettings,
)> {
    let bot_token = env(&config.bot_token_env).with_context(|| format!("渠道 {name} 的机器人令牌"))?;
    let app_token = env(&config.app_token_env).with_context(|| format!("渠道 {name} 的应用级令牌"))?;
    let channel = ip_connectors::slack::SlackChannel::new(ip_connectors::slack::SlackConfig {
        name: name.to_string(),
        bot_token,
        app_token,
        api_url: config
            .api_url
            .clone()
            .unwrap_or_else(|| ip_connectors::slack::DEFAULT_API_URL.to_string()),
        allow_channels: config.allow.channels.clone(),
        retry: ip_connectors::slack::RetryPolicy::default(),
    });
    let settings = crate::channels::ChannelSettings {
        allow_users: config.allow.users.clone(),
        approvers: config.approvers.to_rule().unwrap_or_default(),
        agent: config.agent.as_deref().map(AgentId::from),
    };
    Ok((channel, settings))
}

fn env(var: &str) -> anyhow::Result<String> {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => Ok(v),
        _ => bail!("环境变量 {var} 未设置"),
    }
}
