//! 在线改组织（`docs/ip/m2-spec.md` D-42，桌面外壳后端适配清单第 3 项）。
//!
//! - 控制台和 App 能新建、改、删岗位（改、删是第 ⑦ 项，D-44），新建、改、删员工。改动存进数据库（设置表的 `org.console` 键），
//!   不写回 ip.yaml；启动时合并到 ip.yaml 的组织上，和路由规则一样（维护者 2026-11-27 定）。
//! - 每次改动都把“ip.yaml + 改动”拼成一份完整配置，整份过一遍 [`Config::validate`]：
//!   模型端点、预算和价格、外部引擎要工作目录、定时任务和渠道指定的员工、路由规则……都和 ip.yaml 一样校验。
//!   不过就拒绝，什么都不动。
//! - 在线建的员工只能用默认工作目录（`<data_dir>/workspaces/<id>`），不能指到主机上别的目录：
//!   那等于让一个设备决定员工的 shell 能碰哪里，只有改 ip.yaml 的人能决定。
//! - 改员工的名字、岗位、工具要重启这个员工，他正在干活时拒绝；只改星图形态不用重启。
//!   员工手里拿着岗位定义的副本（模型、预算、说明），所以改岗位也要重启这个岗位的员工。

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, bail};
use ip_core::{Agent, AgentId, Lifecycle, Role, RoleId};
use ip_router::Router;
use ip_runtime::{AgentSetup, RuntimeEvent};
use ip_store::Store;
use ip_tools::{Limits, Sandbox, Toolbox};
use serde::{Deserialize, Serialize};

use crate::App;
use crate::config::{AgentConfig, Config};
use crate::schedule::{ScheduleSpec, ScheduleView};

pub(crate) const KEY: &str = "org.console";

/// 控制台改过的组织，叠在 ip.yaml 上。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    /// 新建的岗位；和 ip.yaml 里同 id 的岗位整个替换它。
    #[serde(default)]
    pub roles: Vec<Role>,
    /// 新建或改过的员工；和 ip.yaml 里同 id 的员工替换它的名字、岗位、工具和形态（工作目录照旧）。
    #[serde(default)]
    pub agents: Vec<ConsoleAgent>,
    /// 删掉的 ip.yaml 里的员工。
    #[serde(default)]
    pub removed_agents: Vec<String>,
    /// 删掉的 ip.yaml 里的岗位（第 ⑦ 项，D-44）。
    #[serde(default)]
    pub removed_roles: Vec<String>,
    /// 新建或改过的定时任务（第 ⑧ 项，D-46），按 id 整个替换 ip.yaml 里的。
    #[serde(default)]
    pub schedules: Vec<ScheduleSpec>,
    /// 删掉的 ip.yaml 里的定时任务。
    #[serde(default)]
    pub removed_schedules: Vec<String>,
    /// 导入 I.P. 包时换上的组织提示词和时区（`docs/ip/desktop.md` 5.4）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utc_offset: Option<String>,
    /// 导入时填的模型价格，键是 `<端点>/<模型>`。端点不在了的不管。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prices: BTreeMap<String, ip_models::Price>,
    /// 本机管理的价格，按地址摘要、端点和模型区分。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub local_prices: BTreeMap<String, ip_models::Price>,
}

/// 控制台建的或改过的一位员工。没有工作目录这一项：在线建的员工用默认工作目录。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsoleAgent {
    pub id: String,
    pub role: String,
    pub name: String,
    pub tools: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub celestial_style: Option<String>,
    /// 组长麾下的小兵（D-50），和 ip.yaml 员工配置里的同名几项一样。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<String>,
    #[serde(default, skip_serializing_if = "Lifecycle::is_persistent")]
    pub lifecycle: Lifecycle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specialty: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charm_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charm_tone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl ConsoleAgent {
    /// 现在生效的一位员工，拿来改。
    fn of(a: &AgentConfig) -> Self {
        ConsoleAgent {
            id: a.id.clone(),
            role: a.role.clone(),
            name: a.name.clone(),
            tools: a.tools,
            celestial_style: a.celestial_style.clone(),
            lead: a.lead.clone(),
            lifecycle: a.lifecycle,
            specialty: a.specialty.clone(),
            charm_style: a.charm_style.clone(),
            charm_tone: a.charm_tone.clone(),
            model: a.model.clone(),
        }
    }

    /// 写到一份员工配置上；工作目录不动。
    fn write_to(&self, x: &mut AgentConfig) {
        x.role.clone_from(&self.role);
        x.name.clone_from(&self.name);
        x.tools = self.tools;
        x.celestial_style.clone_from(&self.celestial_style);
        x.lead.clone_from(&self.lead);
        x.lifecycle = self.lifecycle;
        x.specialty.clone_from(&self.specialty);
        x.charm_style.clone_from(&self.charm_style);
        x.charm_tone.clone_from(&self.charm_tone);
        x.model.clone_from(&self.model);
    }
}

impl Overlay {
    // 接口地址也参与标识，避免同名模型在切换自定义服务时误用旧价格。不在数据库中存地址或凭据。
    fn price_key(base: &Config, slot: &str) -> Option<String> {
        use sha2::{Digest, Sha256};
        let (id, name) = slot.split_once('/')?;
        let url = base.endpoints.get(id)?.base_url.trim_end_matches('/');
        let hash: String = Sha256::digest(url.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Some(format!("{hash}/{id}/{name}"))
    }

    pub(crate) fn has_local_price(&self, base: &Config, slot: &str) -> bool {
        self.prices.contains_key(slot)
            || Self::price_key(base, slot).is_some_and(|k| self.local_prices.contains_key(&k))
    }

    pub(crate) fn set_price(&mut self, base: &Config, slot: String, price: ip_models::Price) {
        if let Some(key) = Self::price_key(base, &slot) {
            self.prices.remove(&slot);
            self.local_prices.insert(key, price);
        }
    }

    pub(crate) fn remove_price(&mut self, base: &Config, slot: &str) {
        self.prices.remove(slot);
        if let Some(key) = Self::price_key(base, slot) {
            self.local_prices.remove(&key);
        }
    }

    /// ip.yaml 加上这些改动。不校验，调用方接着调 [`Config::validate`]。
    pub fn apply(&self, base: &Config) -> Config {
        let mut c = base.clone();
        if let Some(prompt) = &self.org_prompt {
            c.org_prompt.clone_from(prompt);
        }
        if self.utc_offset.is_some() {
            c.utc_offset.clone_from(&self.utc_offset);
        }
        for (model, price) in &self.prices {
            if let Some((ep, model)) = model.split_once('/')
                && let Some(ep) = c.endpoints.get_mut(ep)
            {
                ep.prices.insert(model.into(), *price);
            }
        }
        for (key, price) in &self.local_prices {
            if let Some((_, slot)) = key.split_once('/')
                && Self::price_key(base, slot).as_ref() == Some(key)
                && let Some((id, model)) = slot.split_once('/')
                && let Some(ep) = c.endpoints.get_mut(id)
            {
                ep.prices.insert(model.into(), *price);
            }
        }
        c.roles
            .retain(|r| !self.removed_roles.iter().any(|x| x == r.id.as_str()));
        for role in &self.roles {
            match c.roles.iter_mut().find(|r| r.id == role.id) {
                Some(r) => *r = role.clone(),
                None => c.roles.push(role.clone()),
            }
        }
        c.schedules.retain(|s| !self.removed_schedules.contains(&s.id));
        for spec in &self.schedules {
            match c.schedules.iter_mut().find(|s| s.id == spec.id) {
                Some(s) => *s = spec.clone(),
                None => c.schedules.push(spec.clone()),
            }
        }
        c.agents.retain(|a| !self.removed_agents.contains(&a.id));
        for a in &self.agents {
            match c.agents.iter_mut().find(|x| x.id == a.id) {
                Some(x) => a.write_to(x),
                None => {
                    let mut x = AgentConfig {
                        id: a.id.clone(),
                        role: a.role.clone(),
                        name: a.name.clone(),
                        tools: a.tools,
                        workspace: None,
                        celestial_style: None,
                        lead: None,
                        lifecycle: Lifecycle::Persistent,
                        specialty: None,
                        charm_style: None,
                        charm_tone: None,
                        model: None,
                    };
                    a.write_to(&mut x);
                    c.agents.push(x);
                }
            }
        }
        c
    }
}

/// 桌面版启动时：ip.yaml 加上存下的改动，再把端点不在了的模型换成默认模型。和 [`merge_at_startup`] 不同，读不出来、
/// 校验不过都报错，不悄悄只用 ip.yaml：桌面版的岗位都在改动里，那样用户看到的是一个空的 App。
pub async fn merge_strictly(base: &Config, store: &Store) -> Result<(Config, Overlay), String> {
    let mut overlay = read(store).await?;
    // 旧版导入价只有端点名。在本机首次启动时绑定当时可用的地址，之后切换服务不能带走。
    if !overlay.prices.is_empty() {
        let old_len = overlay.prices.len();
        for (slot, price) in std::mem::take(&mut overlay.prices) {
            if Overlay::price_key(base, &slot).is_some() {
                overlay.set_price(base, slot, price);
            } else {
                overlay.prices.insert(slot, price);
            }
        }
        if overlay.prices.len() != old_len {
            let value = serde_json::to_value(&overlay).map_err(|e| e.to_string())?;
            store.put_setting(KEY, value).await.map_err(|e| e.to_string())?;
        }
    }
    let mut merged = overlay.apply(base);
    for role in merged.fall_back_to_default_model() {
        tracing::warn!(%role, "岗位用的模型没有登记价格，算不了花费，它的每日预算不生效");
    }
    Ok((merged, overlay))
}

/// 读存下的改动；没有时是空的。
pub async fn read(store: &Store) -> Result<Overlay, String> {
    match store.setting(KEY).await {
        Ok(Some(v)) => serde_json::from_value(v).map_err(|e| format!("控制台改过的组织读不出来：{e}")),
        Ok(None) => Ok(Overlay::default()),
        Err(e) => Err(format!("读控制台改过的组织失败：{e}")),
    }
}

/// 启动时读存下的改动；读不出来记一条警告，当作没有。
pub async fn load(store: &Store) -> Overlay {
    read(store).await.unwrap_or_else(|e| {
        tracing::warn!("{e}，这次只用 ip.yaml");
        Overlay::default()
    })
}

/// 启动时：ip.yaml 加上存下的改动，整份校验通过就用合并后的，否则记警告、只用 ip.yaml（改动先不删，
/// 下一次在线改动成功时才覆盖它）。返回生效的配置和内存里的改动。
pub fn merge_at_startup(base: &Config, overlay: Overlay) -> (Config, Overlay) {
    if overlay == Overlay::default() {
        return (base.clone(), overlay);
    }
    let merged = overlay.apply(base);
    match merged.validate() {
        Ok(()) => {
            tracing::info!(
                roles = overlay.roles.len(),
                agents = overlay.agents.len(),
                schedules = overlay.schedules.len(),
                removed = overlay.removed_agents.len() + overlay.removed_roles.len() + overlay.removed_schedules.len(),
                "使用控制台改过的组织"
            );
            (merged, overlay)
        }
        Err(e) => {
            tracing::warn!(error = %e, "控制台改过的组织和现在的 ip.yaml 对不上，这次只用 ip.yaml");
            (base.clone(), Overlay::default())
        }
    }
}

/// 组装员工要用的东西，启动时和在线新建时共用。
pub struct AgentFactory {
    pub data_dir: PathBuf,
    pub sandbox: Sandbox,
    /// 见 [`Config::unisolated_shell`]。
    pub unisolated_shell: bool,
    pub mcp: Option<Arc<ip_mcp::McpHub>>,
    pub data: Option<Arc<ip_data::DataHub>>,
    pub engines: BTreeMap<String, Arc<dyn ip_runtime::engine::Engine>>,
}

impl AgentFactory {
    /// 按员工的配置组装 [`AgentSetup`]；有工具时建好工作目录，一起返回。`agents` 是整个组织的员工，
    /// 用来找临时小兵的组长：临时小兵和组长用同一个工作目录（D-59），组长读得到他写的报告。
    pub fn setup(
        &self,
        a: &AgentConfig,
        role: &Role,
        agents: &[AgentConfig],
    ) -> anyhow::Result<(AgentSetup, Option<PathBuf>)> {
        let lead = agents
            .iter()
            .find(|l| a.lifecycle == ip_core::Lifecycle::Ephemeral && a.lead.as_deref() == Some(l.id.as_str()));
        let (toolbox, workspace) = if a.tools {
            let ws = match lead.map_or(&a.workspace, |l| &l.workspace) {
                Some(ws) => {
                    if !ws.is_dir() {
                        bail!("数字员工 {} 的工作目录 {} 不存在", a.id, ws.display());
                    }
                    ws.clone()
                }
                None => {
                    let ws = self.data_dir.join("workspaces").join(lead.map_or(&a.id, |l| &l.id));
                    std::fs::create_dir_all(&ws).with_context(|| format!("创建工作目录 {}", ws.display()))?;
                    ws
                }
            };
            let mut toolbox = Toolbox::new(&ws, self.sandbox.clone(), Limits::default())?;
            if self.unisolated_shell {
                toolbox = toolbox.allow_unisolated_shell();
            }
            (Some(toolbox), Some(ws))
        } else {
            (None, None)
        };
        let setup = AgentSetup {
            agent: a.agent(),
            role: role.clone(),
            toolbox,
            mcp: self.mcp.clone(),
            data: self.data.clone(),
            engine: self.engines.get(&a.role).cloned(),
        };
        Ok((setup, workspace))
    }
}

/// 在线改组织的状态。
pub struct OrgAdmin {
    /// ip.yaml 原样（相对路径已换算）。
    pub base: Config,
    pub factory: AgentFactory,
    /// 控制台的改动。这把锁也串行化所有组织改动。
    pub overlay: tokio::sync::Mutex<Overlay>,
}

/// `create_agent` 的参数。带 `lead` 就是给这位组长编一个小兵（D-50）。
#[derive(Default)]
pub struct NewAgent {
    pub id: AgentId,
    pub role: RoleId,
    pub name: String,
    pub tools: bool,
    pub celestial_style: Option<String>,
    pub lead: Option<AgentId>,
    pub lifecycle: Lifecycle,
    pub specialty: Option<String>,
    pub charm_style: Option<String>,
    pub charm_tone: Option<String>,
    pub model: Option<String>,
}

/// `update_agent` 的参数；没给的不改。字符串的几项给空字符串是清掉（`celestial_style` 清掉是回到 App 自己挑）。
/// 不能改 `lead`：换组长等于换一个小兵，删了重建。
#[derive(Default)]
pub struct AgentPatch {
    pub name: Option<String>,
    pub role: Option<RoleId>,
    pub tools: Option<bool>,
    pub celestial_style: Option<String>,
    pub lifecycle: Option<Lifecycle>,
    pub specialty: Option<String>,
    pub charm_style: Option<String>,
    pub charm_tone: Option<String>,
    pub model: Option<String>,
}

/// 空字符串当作没写。
fn non_empty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// 这位员工麾下的小兵。
fn sub_agents_of<'a>(config: &'a Config, lead: &AgentId) -> Vec<&'a str> {
    config
        .agents
        .iter()
        .filter(|a| a.lead.as_deref() == Some(lead.as_str()))
        .map(|a| a.id.as_str())
        .collect()
}

/// 新建一个岗位（没有员工也行），回复建好的岗位。
pub async fn create_role(app: &App, role: Role) -> Result<Role, String> {
    if !id_ok(role.id.as_str()) {
        return Err(format!("岗位 id `{}` 只能包含字母、数字、`-` 和 `_`", role.id));
    }
    let id = role.id.clone();
    change(app, |_base, current, overlay| {
        if current.roles.iter().any(|r| r.id == role.id) {
            return Err(format!("岗位 {} 已经有了", role.id));
        }
        overlay.removed_roles.retain(|r| r != role.id.as_str());
        overlay.roles.retain(|r| r.id != role.id);
        overlay.roles.push(role);
        Ok(())
    })
    .await?;
    app.org().role(&id).cloned().ok_or_else(|| format!("岗位 {id} 没建上"))
}

/// 改一个岗位（D-44），ip.yaml 里的也行：给出整个岗位，按 id 整个替换。这个岗位的员工要重启才用上
/// 新的模型、预算和说明，他们有人在干活时回错误。回复改完的岗位。
pub async fn update_role(app: &App, role: Role) -> Result<Role, String> {
    let id = role.id.clone();
    change(app, |_base, current, overlay| {
        let mut role = role;
        let Some(stored) = current.roles.iter().find(|r| r.id == role.id) else {
            return Err(format!("找不到岗位 {}", role.id));
        };
        // 控制台把看到的整个岗位改完发回来，里面没动过的模型和预算可能是默认模型顶替过的。
        if let Some(shown) = shown(current).roles.iter().find(|r| r.id == role.id) {
            keep_stored(&mut role.model.default, &shown.model.default, &stored.model.default);
            keep_stored(&mut role.model.escalate, &shown.model.escalate, &stored.model.escalate);
            keep_stored(
                &mut role.budget_per_day_usd,
                &shown.budget_per_day_usd,
                &stored.budget_per_day_usd,
            );
        }
        overlay.roles.retain(|r| r.id != role.id);
        overlay.roles.push(role);
        Ok(())
    })
    .await?;
    app.org().role(&id).cloned().ok_or_else(|| format!("岗位 {id} 不见了"))
}

/// 删掉一个岗位（D-44），ip.yaml 里的也行。还有员工在这个岗位、或者引擎、MCP 服务器、数据源、记忆、
/// 团队上下文、路由规则、定时任务还指着它时回错误（和 ip.yaml 一样整份校验）。它的记忆和花费记录留着。
pub async fn delete_role(app: &App, id: &RoleId) -> Result<(), String> {
    change(app, |base, current, overlay| {
        if !current.roles.iter().any(|r| &r.id == id) {
            return Err(format!("找不到岗位 {id}"));
        }
        let staff: Vec<&str> = current
            .agents
            .iter()
            .filter(|a| a.role == id.as_str())
            .map(|a| a.id.as_str())
            .collect();
        if !staff.is_empty() {
            return Err(format!(
                "岗位 {id} 还有员工：{}，先把他们删掉或换到别的岗位",
                staff.join("、")
            ));
        }
        overlay.roles.retain(|r| &r.id != id);
        let in_yaml = base.roles.iter().any(|r| &r.id == id);
        if in_yaml && !overlay.removed_roles.iter().any(|r| r == id.as_str()) {
            overlay.removed_roles.push(id.to_string());
        }
        Ok(())
    })
    .await
}

/// 新建一位员工并启动他，回复他的样子。
pub async fn create_agent(app: &App, new: NewAgent) -> Result<Agent, String> {
    if new.name.trim().is_empty() {
        return Err("员工的名字不能为空".into());
    }
    let id = new.id.clone();
    change(app, |_base, current, overlay| {
        if current.agents.iter().any(|a| a.id == new.id.as_str()) {
            return Err(format!("员工 {} 已经有了", new.id));
        }
        overlay.removed_agents.retain(|r| r != new.id.as_str());
        overlay.agents.retain(|a| a.id != new.id.as_str());
        overlay.agents.push(ConsoleAgent {
            id: new.id.to_string(),
            role: new.role.to_string(),
            name: new.name.trim().to_string(),
            tools: new.tools,
            celestial_style: non_empty(new.celestial_style),
            lead: new.lead.map(|l| l.to_string()),
            lifecycle: new.lifecycle,
            specialty: non_empty(new.specialty),
            charm_style: non_empty(new.charm_style),
            charm_tone: non_empty(new.charm_tone),
            model: non_empty(new.model),
        });
        Ok(())
    })
    .await?;
    find_agent(app, &id)
}

/// 改一位员工（ip.yaml 里的也行），回复改完的样子。
pub async fn update_agent(app: &App, id: &AgentId, patch: AgentPatch) -> Result<Agent, String> {
    if patch.name.as_ref().is_some_and(|n| n.trim().is_empty()) {
        return Err("员工的名字不能为空".into());
    }
    change(app, |_base, current, overlay| {
        let Some(now) = current.agents.iter().find(|a| a.id == id.as_str()) else {
            return Err(format!("找不到员工 {id}"));
        };
        let mut next = ConsoleAgent::of(now);
        if let Some(name) = patch.name {
            next.name = name.trim().to_string();
        }
        if let Some(role) = patch.role {
            let subs = sub_agents_of(current, id);
            if role.as_str() != next.role && !subs.is_empty() {
                return Err(format!("{id} 麾下还有小兵：{}，先把他们删掉再换岗位", subs.join("、")));
            }
            next.role = role.to_string();
        }
        if let Some(tools) = patch.tools {
            next.tools = tools;
        }
        if let Some(style) = patch.celestial_style {
            next.celestial_style = (!style.is_empty()).then_some(style);
        }
        if let Some(lifecycle) = patch.lifecycle {
            next.lifecycle = lifecycle;
        }
        for (field, value) in [
            (&mut next.specialty, patch.specialty),
            (&mut next.charm_style, patch.charm_style),
            (&mut next.charm_tone, patch.charm_tone),
        ] {
            if value.is_some() {
                *field = non_empty(value);
            }
        }
        if patch.model.is_some() {
            let mut model = non_empty(patch.model);
            if let Some(shown) = shown(current).agents.iter().find(|a| a.id == id.as_str()) {
                keep_stored(&mut model, &shown.model, &next.model);
            }
            next.model = model;
        }
        overlay.agents.retain(|a| a.id != id.as_str());
        overlay.agents.push(next);
        Ok(())
    })
    .await?;
    find_agent(app, id)
}

/// 删掉一位员工（ip.yaml 里的也行）。他的对话、任务、记忆和工作目录都留着。
/// 组长麾下还有小兵时拒绝删，要先删小兵（D-50，维护者 2026-11-28 定）。
pub async fn delete_agent(app: &App, id: &AgentId) -> Result<(), String> {
    change(app, |base, current, overlay| {
        if !current.agents.iter().any(|a| a.id == id.as_str()) {
            return Err(format!("找不到员工 {id}"));
        }
        let subs = sub_agents_of(current, id);
        if !subs.is_empty() {
            return Err(format!("{id} 麾下还有小兵：{}，先把他们删掉", subs.join("、")));
        }
        overlay.agents.retain(|a| a.id != id.as_str());
        let in_yaml = base.agents.iter().any(|a| a.id == id.as_str());
        if in_yaml && !overlay.removed_agents.iter().any(|r| r == id.as_str()) {
            overlay.removed_agents.push(id.to_string());
        }
        Ok(())
    })
    .await
}

/// 组长派的临时小兵（D-59）：和 App 在线改组织走同一条路（存数据库、整份校验、推 `org_changed`）。
pub struct SubAgentHost(pub App);

impl ip_runtime::sub_agents::SubAgentHost for SubAgentHost {
    fn spawn(
        &self,
        req: ip_runtime::sub_agents::SpawnRequest,
    ) -> ip_runtime::engine::BoxFuture<'_, Result<Agent, String>> {
        Box::pin(spawn_temporary(&self.0, req))
    }

    fn retire(&self, id: AgentId) -> ip_runtime::engine::BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            // 只收临时小兵：常驻的由人在 App 里删。
            let temporary = self
                .0
                .runtime
                .agents()
                .iter()
                .any(|a| a.id == id && a.is_sub_agent() && !a.lifecycle.is_persistent());
            if !temporary {
                return Err(format!("{id} 不是临时小兵，不自动收起"));
            }
            delete_agent(&self.0, &id).await
        })
    }
}

/// 建一个临时小兵：id 是 `<组长>-tmp-<6 位>`，工具开关跟组长，石雕形态轮着挑。
async fn spawn_temporary(app: &App, req: ip_runtime::sub_agents::SpawnRequest) -> Result<Agent, String> {
    let lead = app
        .runtime
        .agents()
        .into_iter()
        .find(|a| a.id == req.lead)
        .ok_or_else(|| format!("找不到组长 {}", req.lead))?;
    let mut last = String::new();
    // id 撞上已有的员工时换一个再试。
    for _ in 0..3 {
        let tail = ip_core::ThreadId::new().to_string();
        let tail = &tail[tail.len() - 6..];
        let id = AgentId::from(format!("{}-tmp-{tail}", req.lead));
        let style =
            ip_core::CHARM_STYLES[usize::from_str_radix(&tail[5..], 16).unwrap_or(0) % ip_core::CHARM_STYLES.len()];
        match create_agent(
            app,
            NewAgent {
                id,
                role: req.role.clone(),
                name: req.name.clone(),
                tools: lead.tools_enabled,
                lead: Some(lead.id.clone()),
                lifecycle: Lifecycle::Ephemeral,
                specialty: Some(req.specialty.clone()),
                charm_style: Some(style.to_string()),
                ..NewAgent::default()
            },
        )
        .await
        {
            Ok(a) => return Ok(a),
            Err(e) if e.ends_with("已经有了") => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

/// 新建一条定时任务，或按 id 整个替换（D-46）。回复改完后的整张表。
pub async fn save_schedule(app: &App, spec: ScheduleSpec) -> Result<Vec<ScheduleView>, String> {
    change(app, |_base, _current, overlay| {
        overlay.removed_schedules.retain(|s| s != &spec.id);
        overlay.schedules.retain(|s| s.id != spec.id);
        overlay.schedules.push(spec);
        Ok(())
    })
    .await?;
    app.runtime.publish(RuntimeEvent::SchedulesChanged);
    crate::schedule::views(app).await
}

/// 启用或停用一条定时任务（D-46）。回复改完后的整张表。
pub async fn set_schedule_enabled(app: &App, id: &str, enabled: bool) -> Result<Vec<ScheduleView>, String> {
    change(app, |_base, current, overlay| {
        let Some(now) = current.schedules.iter().find(|s| s.id == id) else {
            return Err(format!("没有定时任务 {id}"));
        };
        let mut next = now.clone();
        next.enabled = enabled;
        overlay.schedules.retain(|s| s.id != id);
        overlay.schedules.push(next);
        Ok(())
    })
    .await?;
    app.runtime.publish(RuntimeEvent::SchedulesChanged);
    crate::schedule::views(app).await
}

/// 删掉一条定时任务（D-46），ip.yaml 里的也行。回复改完后的整张表。
pub async fn delete_schedule(app: &App, id: &str) -> Result<Vec<ScheduleView>, String> {
    change(app, |base, current, overlay| {
        if !current.schedules.iter().any(|s| s.id == id) {
            return Err(format!("没有定时任务 {id}"));
        }
        overlay.schedules.retain(|s| s.id != id);
        let in_yaml = base.schedules.iter().any(|s| s.id == id);
        if in_yaml && !overlay.removed_schedules.iter().any(|s| s == id) {
            overlay.removed_schedules.push(id.to_string());
        }
        Ok(())
    })
    .await?;
    app.runtime.publish(RuntimeEvent::SchedulesChanged);
    crate::schedule::views(app).await
}

fn find_agent(app: &App, id: &AgentId) -> Result<Agent, String> {
    app.runtime
        .agents()
        .into_iter()
        .find(|a| &a.id == id)
        .ok_or_else(|| format!("员工 {id} 没启动起来"))
}

/// 员工和岗位 id 的字符集，和 ip.yaml 的员工 id 一样。
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// 改名字、岗位、工具、工作目录、组长、专项职责、模型要重启员工；只改星图形态和石雕不用。
fn needs_respawn(a: &AgentConfig, b: &AgentConfig) -> bool {
    a.role != b.role
        || a.name != b.name
        || a.tools != b.tools
        || a.workspace != b.workspace
        || a.lead != b.lead
        || a.lifecycle != b.lifecycle
        || a.specialty != b.specialty
        || a.model != b.model
}

/// 只给 App 画图用的几项。
fn looks_changed(a: &AgentConfig, b: &AgentConfig) -> bool {
    a.celestial_style != b.celestial_style || a.charm_style != b.charm_style || a.charm_tone != b.charm_tone
}

/// 存下的组织在控制台里看到的样子：不在了的端点换成了默认模型（只有桌面版会换，见 `fall_back_to_default_model`）。
fn shown(stored: &Config) -> Config {
    let mut shown = stored.clone();
    shown.fall_back_to_default_model();
    shown
}

/// 发回来的和看到的一样，就是没改：留着存下的，换回原来的提供商时照旧。
fn keep_stored<T: Clone + PartialEq>(sent: &mut T, shown: &T, stored: &T) {
    if sent == shown {
        sent.clone_from(stored);
    }
}

/// 一次组织改动：在改动的副本上做 `edit`，拼出完整配置整份校验，再让运行时、路由、存储跟上，推 `org_changed`。
/// `edit` 拿到 ip.yaml 原样、存下的配置（端点不在了的模型没换成默认模型）和改动的副本。
async fn change(
    app: &App,
    edit: impl FnOnce(&Config, &Config, &mut Overlay) -> Result<(), String>,
) -> Result<(), String> {
    let admin = app
        .org_admin
        .as_ref()
        .ok_or("这台主机不是按 ip.yaml 启动的，不能在线改组织")?;
    let mut overlay = admin.overlay.lock().await;
    crate::pack::check_restarted(app)?;
    // 和保存路由规则互斥：两边都会换掉路由。
    let _rules = app.rules_lock.lock().await;
    let current = overlay.apply(&admin.base);
    let mut next_overlay = overlay.clone();
    // 给 `edit` 看的是存下的样子；下面比较和启动员工用换过端点的（桌面版，没有默认模型时一样）。
    edit(&admin.base, &current, &mut next_overlay)?;
    let (mut current, mut next) = (current, next_overlay.apply(&admin.base));
    let budgets = |config: &Config| -> HashMap<RoleId, Option<f64>> {
        let roles = config.roles.iter();
        roles.map(|r| (r.id.clone(), r.budget_per_day_usd)).collect()
    };
    let (budgets_before, budgets_after) = (budgets(&current), budgets(&next));
    let unpriced = current.fall_back_to_default_model();
    // 导入的岗位算不了花费时只去掉预算；人在线新设、改过的预算不能悄悄不生效。
    if let Some(role) = next
        .fall_back_to_default_model()
        .into_iter()
        .find(|r| !unpriced.contains(r) || budgets_before.get(r) != budgets_after.get(r))
    {
        return Err(format!(
            "岗位 {role} 设了每日预算，但它用的模型没有登记价格，算不了花费；去掉预算，或者换一个有价格的模型"
        ));
    }
    next.validate().map_err(|e| e.to_string())?;
    let schedules = next.schedules().map_err(|e| e.to_string())?;
    let org = next.org();
    let agents: Vec<Agent> = next.agents.iter().map(AgentConfig::agent).collect();
    let router = Router::new(app.router().spec().clone(), &org, &agents)
        .map_err(|e| format!("现在的路由规则和改后的组织对不上：{e}"))?;

    let rt = &app.runtime;
    let old_org = current.org();
    let old: HashMap<&str, &AgentConfig> = current.agents.iter().map(|a| (a.id.as_str(), a)).collect();
    let new: HashMap<&str, &AgentConfig> = next.agents.iter().map(|a| (a.id.as_str(), a)).collect();
    // 员工手里拿着岗位定义的副本（模型、预算、说明）：岗位改了也要重启。
    let respawn = |a: &AgentConfig, b: &AgentConfig| {
        needs_respawn(a, b) || old_org.role(&RoleId::from(a.role.as_str())) != org.role(&RoleId::from(b.role.as_str()))
    };
    let mut workspaces = (*app.workspaces()).clone();
    // 先停掉要删和要重启的：他在干活时这里就报错返回，什么都还没动。
    for (id, a) in &old {
        if new.get(id).is_none_or(|b| respawn(a, b)) {
            let id = AgentId::from(*id);
            rt.remove_agent(&id).await.map_err(|e| e.to_string())?;
            workspaces.remove(&id);
        }
    }
    for role in &old_org.roles {
        if org.role(&role.id).is_none() {
            rt.remove_role(&role.id);
        }
    }
    for role in &org.roles {
        rt.add_role(role.clone());
    }
    for (id, b) in &new {
        if old.get(id).is_none_or(|a| respawn(a, b)) {
            let role = org.role(&RoleId::from(b.role.as_str())).ok_or("岗位不存在")?;
            let (setup, workspace) = admin
                .factory
                .setup(b, role, &next.agents)
                .map_err(|e| format!("{e:#}"))?;
            rt.spawn_agent(setup).map_err(|e| e.to_string())?;
            if let Some(ws) = workspace {
                workspaces.insert(AgentId::from(*id), ws);
            }
        } else if old.get(id).is_some_and(|a| looks_changed(a, b)) {
            rt.set_agent_looks(&b.agent()).map_err(|e| e.to_string())?;
        }
    }
    app.set_org(org.clone());
    app.set_router(router);
    app.set_workspaces(workspaces);
    app.set_schedules(schedules);
    let org_changed = current.roles != next.roles || current.agents != next.agents;
    let value = serde_json::to_value(&next_overlay).map_err(|e| e.to_string())?;
    let saved = rt.store().put_setting(KEY, value).await;
    *overlay = next_overlay;
    // 只改了定时任务时不推 org_changed：岗位和员工没变。
    if org_changed {
        rt.publish(RuntimeEvent::OrgChanged {
            roles: org.roles.clone(),
            agents: rt.agents(),
        });
    }
    saved
        .map(|_| ())
        .map_err(|e| format!("已经生效，但没能存下，重启后会回到原来的样子：{e}"))
}
