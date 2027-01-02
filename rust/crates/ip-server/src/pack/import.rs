//! 导入（`docs/ip/desktop.md` 5.4）：和本机现在的样子逐项比，算出要做什么，人确认以后一次写完。
//!
//! 只写数据库（`org.console`、`router.spec`、岗位记忆）和团队上下文仓库，不写 ip.yaml。运行中的员工不动，
//! 重启内核以后才用上。
//!
//! 比的时候每一项看三样：包里的、本机的、上次导入同一来源时记下的两个哈希（那时包里的、那时本机的）。
//! 本机没改过就跟着包更新；两边都改过的由人选，默认留本机的。团队上下文按条目比，在 TCMS 那边做。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};

use ip_core::RoleId;
use ip_models::Price;
use ip_pack::{Ignored, Opened, Pack, ToolNeed};
use ip_router::{Fallback, Router, RouterSpec};
use ip_runtime::memory::{self, Layer};
use ip_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tcms_embed::pack::{ImportReport, Incoming};

use super::export;
use crate::config::{AgentConfig, Config};
use crate::org_admin::{ConsoleAgent, Overlay};
use crate::schedule::ScheduleSpec;

/// 导入过哪些来源，每个来源各项的哈希。
const SOURCES_KEY: &str = "pack.sources";
/// 导入做到一半的记号：团队上下文写了、数据库还没写。启动时看到它就退回。
const PENDING_KEY: &str = "pack.pending";

/// 往哪里导入。
pub struct Host<'a> {
    /// ip.yaml 原样。
    pub base: &'a Config,
    pub store: &'a Store,
    /// 内置的团队上下文；没有时包里的那一份跳过。
    pub tcms: Option<&'a tcms_embed::Reviewer>,
    /// 接上的外部工具：ip.yaml 里的和用户在“工具”页接的。
    pub servers: &'a BTreeMap<String, ip_mcp::ServerConfig>,
}

/// 人在预览页选的。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Choices {
    /// 这些项用包里的（[`Item::key`]）；没写的留本机的。
    pub take: BTreeSet<String>,
    /// 给没有价格的模型填的价格，键是完整模型名。不填的话，用它的岗位的每日预算不生效。
    pub prices: BTreeMap<String, Price>,
}

/// 一项会怎么样。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// 本机没有，加上。
    New,
    /// 本机没改过，换成包里的。
    Update,
    /// 一样，或者包里没变，不动。
    Same,
    /// 本机改过、包里没变，留本机的。
    Kept,
    /// 两边不一样，要人选。
    Conflict,
    /// 上次导入过、本机删掉了，要人选加不加回来。
    Removed,
    /// 上次导入过、这次包里没有了；本机的留着。
    Gone,
    /// 加不上，原因在 [`Report::skipped`]。
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    /// 选的时候用它指这一项，如 `role/macro`。
    pub key: String,
    /// 给人看的名字，如“岗位 宏观研究员”。
    pub title: String,
    pub state: State,
    /// 用包里的吗。只有 `Conflict` 和 `Removed` 可以选。
    pub take: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoleView {
    pub id: String,
    pub name: String,
    /// 整段说明，会进这个岗位的提示词。
    pub description: String,
    pub model: String,
    /// 在这台主机上实际用的模型。
    pub uses: String,
    pub budget_per_day_usd: Option<f64>,
    pub agents: usize,
    /// 有 shell 和文件工具的员工。
    pub agents_with_tools: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MissingPrice {
    pub role: String,
    pub model: String,
}

/// 导入会做什么，或者做了什么。预览和结果是同一个样子。
#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub name: String,
    pub source: String,
    pub exported_ms: i64,
    pub kernel: String,
    /// 上次导入同一来源的时间。
    pub previous_ms: Option<i64>,
    pub roles: Vec<RoleView>,
    pub items: Vec<Item>,
    pub schedules: usize,
    /// 团队上下文；包里没有、或这台主机没有内置的团队上下文时为空。
    pub context: Option<ImportReport>,
    /// 包里的岗位要用、这台主机还没接，或者接了但没给这些岗位用的外部工具。
    pub missing_tools: Vec<ToolNeed>,
    /// 设了每日预算、但在这台主机上用的模型没有价格的岗位：预算存着，有了价格才生效。
    pub missing_prices: Vec<MissingPrice>,
    /// 没导入的东西和原因。
    pub skipped: Vec<Ignored>,
    /// 来源用了、没带进包里的东西。
    pub left_out: Vec<String>,
    /// 改过才导入的地方。
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Hashes {
    pack: String,
    local: String,
}

/// 一个来源上次导入时的样子。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Source {
    pub name: String,
    imported_ms: i64,
    items: BTreeMap<String, Hashes>,
    /// 团队上下文每条的哈希（[`ImportReport::baseline`]）。
    context: BTreeMap<String, String>,
    pub tool_needs: Vec<ToolNeed>,
}

type Sources = BTreeMap<String, Source>;

/// 导入过哪些来源。
pub(super) async fn sources(store: &Store) -> Result<Sources, String> {
    match store.setting(SOURCES_KEY).await.map_err(|e| e.to_string())? {
        Some(v) => serde_json::from_value(v).map_err(|e| format!("以前的导入记录读不出来：{e}")),
        None => Ok(Sources::default()),
    }
}

/// 本地 TCMS 实例的轻量句柄，供 `ip import` 在 ToB 主机带本地团队上下文仓库时复用同一套导入与回滚逻辑。
pub struct LocalContext {
    tcms: tcms_embed::Tcms,
    reviewer: tcms_embed::Reviewer,
}

impl LocalContext {
    pub async fn open(db: PathBuf, repo: PathBuf, reviewer_name: &str) -> Result<Self, String> {
        let tcms = tcms_embed::Tcms::open(tcms_embed::Options { db, repo })
            .await
            .map_err(|e| format!("打开团队上下文失败：{e}"))?;
        let reviewer = tcms
            .reviewer(reviewer_name)
            .map_err(|e| format!("初始化团队上下文审核人失败：{e}"))?;
        Ok(Self { tcms, reviewer })
    }

    pub fn reviewer(&self) -> &tcms_embed::Reviewer {
        &self.reviewer
    }

    pub async fn flush(&self) {
        let _ = self.tcms.flush().await;
    }
}

/// 从磁盘读取并校验一个 `.ipctx` 文件。
pub fn read_file(path: &Path) -> Result<Opened, String> {
    let file = File::open(path).map_err(|e| format!("打不开 {}：{e}", path.display()))?;
    ip_pack::read(file).map_err(|e| e.to_string())
}

/// ToB 反向导入时，把包里在本机 `ip.yaml` 中不存在的端点改映射到 `fallback_model`（`<端点>/<模型>`）。
/// 升级模型与员工单独指定的模型若端点不存在则清空，回退到岗位默认模型。返回改写说明。
pub fn remap_missing_endpoints(
    opened: &mut Opened,
    config: &Config,
    fallback_model: &str,
) -> Result<Vec<String>, String> {
    let Some((ep, model)) = fallback_model.split_once('/') else {
        return Err(format!("--default-model `{fallback_model}` 要写成 `<端点>/<模型>`"));
    };
    if model.is_empty() || !config.endpoints.contains_key(ep) {
        return Err(format!("--default-model `{fallback_model}` 的端点 `{ep}` 不在配置里"));
    }
    let has = |slot: &str| {
        slot.split_once('/')
            .is_some_and(|(name, m)| !m.is_empty() && config.endpoints.contains_key(name))
    };
    let mut notes = Vec::new();
    for role in &mut opened.pack.org.roles {
        if !has(&role.model.default) {
            let old = std::mem::replace(&mut role.model.default, fallback_model.to_string());
            notes.push(format!(
                "岗位 {} 的默认模型 {} 改映射到 {}",
                role.id, old, fallback_model
            ));
        }
        if let Some(esc) = &role.model.escalate
            && !has(esc)
        {
            notes.push(format!("岗位 {} 的升级模型 {} 端点不存在，已清除", role.id, esc));
            role.model.escalate = None;
        }
    }
    for agent in &mut opened.pack.org.agents {
        if let Some(m) = &agent.model
            && !has(m)
        {
            notes.push(format!("员工 {} 的单独模型 {} 端点不存在，已清除", agent.id, m));
            agent.model = None;
        }
    }
    if let Some(router) = &mut opened.pack.router
        && let Some(sem) = &mut router.semantic
        && !has(&sem.model)
    {
        let old = std::mem::replace(&mut sem.model, fallback_model.to_string());
        notes.push(format!("语义路由模型 {} 改映射到 {}", old, fallback_model));
    }
    Ok(notes)
}

/// 只看会做什么，什么都不写。
pub async fn preview(host: &Host<'_>, opened: &Opened, choices: &Choices) -> Result<Report, String> {
    let mut plan = plan(host, opened, choices).await?;
    if let Some((tcms, incoming)) = context(host, opened, &mut plan) {
        plan.report.context = Some(tcms.preview_import(incoming).await.map_err(|e| e.to_string())?);
    }
    Ok(plan.report)
}

/// 导入。要么都写进去，要么都没写。**调用的人先备份好**，并且拦住别处同时改组织和路由。
pub async fn import(host: &Host<'_>, opened: &Opened, choices: &Choices) -> Result<Report, String> {
    // 上次断在半路的先退回，不然会把那一半当成本机自己的。
    recover(host.store, host.tcms).await?;
    let mut plan = plan(host, opened, choices).await?;
    let store = |e: ip_store::StoreError| e.to_string();

    let mut undo = None;
    if let Some((tcms, incoming)) = context(host, opened, &mut plan) {
        let previous = tcms.head().map_err(|e| e.to_string())?;
        // 两边不是同一个数据库，没法放进一个事务：先记下从哪来的，断在中间时启动时退回。
        let pending = Pending {
            previous: previous.clone(),
        };
        let pending = serde_json::to_value(pending).map_err(|e| e.to_string())?;
        host.store.put_setting(PENDING_KEY, pending).await.map_err(store)?;
        match tcms.import(incoming).await {
            Ok(done) => {
                plan.source.context.clone_from(&done.baseline);
                plan.report.context = Some(done);
                undo = Some((tcms, previous));
            }
            Err(e) => {
                host.store.put_setting(PENDING_KEY, Value::Null).await.map_err(store)?;
                return Err(format!("导入团队上下文失败，什么都没改：{e}"));
            }
        }
    }

    let written = write(host.store, &plan).await;
    if let Err(e) = written {
        if let Some((tcms, previous)) = undo {
            tcms.undo_import(previous.as_deref())
                .await
                .map_err(|u| format!("写数据库失败（{e}），团队上下文也没能退回（{u}），重启程序会再退一次"))?;
            // 记号清不掉也不要紧：启动时看到已经退回了，只清记号。
            let _ = host.store.put_setting(PENDING_KEY, Value::Null).await;
        }
        return Err(format!("写数据库失败，什么都没改：{e}"));
    }
    Ok(plan.report)
}

#[derive(Serialize, Deserialize)]
struct Pending {
    previous: Option<String>,
}

/// 上次导入断在半路（程序被杀、断电）时，把已经写进去的团队上下文退回。启动时、开始干活以前调。
pub async fn recover(store: &Store, tcms: Option<&tcms_embed::Reviewer>) -> Result<bool, String> {
    let Some(value) = store.setting(PENDING_KEY).await.map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let Some(pending) = serde_json::from_value::<Option<Pending>>(value).map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let tcms = tcms.ok_or("上次导入没做完，要打开团队上下文才能退回")?;
    let moved = tcms.head().map_err(|e| e.to_string())? != pending.previous;
    if moved {
        tcms.undo_import(pending.previous.as_deref())
            .await
            .map_err(|e| format!("退回上次没做完的导入失败：{e}"))?;
    }
    store
        .put_setting(PENDING_KEY, Value::Null)
        .await
        .map_err(|e| e.to_string())?;
    Ok(moved)
}

/// 算好了、还没写的一次导入。
struct Plan {
    report: Report,
    overlay: Overlay,
    router: Option<RouterSpec>,
    memory: Vec<(String, Value)>,
    sources: Sources,
    id: String,
    source: Source,
}

async fn write(store: &Store, plan: &Plan) -> Result<(), String> {
    let json = |v: serde_json::Result<Value>| v.map_err(|e| e.to_string());
    let mut sources = plan.sources.clone();
    sources.insert(plan.id.clone(), plan.source.clone());
    let mut values = vec![
        (
            crate::org_admin::KEY.to_string(),
            json(serde_json::to_value(&plan.overlay))?,
        ),
        (SOURCES_KEY.to_string(), json(serde_json::to_value(&sources))?),
        (PENDING_KEY.to_string(), Value::Null),
    ];
    if let Some(router) = &plan.router {
        values.push((crate::rules::SPEC_KEY.to_string(), json(serde_json::to_value(router))?));
    }
    values.extend(plan.memory.iter().cloned());
    store.put_settings(values).await.map(|_| ()).map_err(|e| e.to_string())
}

/// 包里的团队上下文要不要导入、怎么导入。
fn context<'a>(host: &Host<'a>, opened: &Opened, plan: &mut Plan) -> Option<(&'a tcms_embed::Reviewer, Incoming)> {
    if opened.pack.context.is_empty() {
        return None;
    }
    let Some(tcms) = host.tcms else {
        plan.report.skipped.push(Ignored {
            what: format!("团队上下文（{} 个文件）", opened.pack.context.len()),
            why: "这台主机没有内置的团队上下文".into(),
        });
        return None;
    };
    let label = one_line(&opened.pack.manifest.name);
    Some((
        tcms,
        Incoming {
            files: opened.pack.context.clone(),
            baseline: plan.source.context.clone(),
            source: plan.id.clone(),
            label: if label.is_empty() { "I.P. 包".into() } else { label },
        },
    ))
}

fn one_line(text: &str) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(80)
        .collect();
    line.trim().to_string()
}

async fn plan(host: &Host<'_>, opened: &Opened, choices: &Choices) -> Result<Plan, String> {
    let pack = &opened.pack;
    if let Some((model, _)) = choices.prices.iter().find(|(_, p)| !p.valid()) {
        return Err(format!("模型 {model} 的价格不对"));
    }
    let overlay = crate::org_admin::read(host.store).await?;
    let current = overlay.apply(host.base);
    let sources = sources(host.store).await?;
    let id = pack.manifest.source.clone();
    let source = sources.get(&id).cloned().unwrap_or_default();
    let saved = host
        .store
        .setting(crate::rules::SPEC_KEY)
        .await
        .map_err(|e| e.to_string())?;
    let router = match saved {
        Some(v) => serde_json::from_value(v).map_err(|e| format!("现在的路由规则读不出来：{e}"))?,
        None => host.base.router.clone(),
    };

    let mut draft = Draft {
        host,
        choices,
        previous: source.items.clone(),
        overlay,
        config: current,
        items: Vec::new(),
        hashes: source.items.clone(),
        skipped: opened.ignored.clone(),
        notes: Vec::new(),
        missing_prices: Vec::new(),
    };
    for (slot, price) in &choices.prices {
        draft.overlay.set_price(host.base, slot.clone(), *price);
    }
    draft.config = draft.overlay.apply(host.base);
    draft.prompts(pack);
    draft.roles(pack);
    draft.agents(pack);
    draft.schedules(pack);
    let router = draft.router(pack, &router);
    let memory = draft.memory(pack).await?;
    draft.gone();

    // 逐项都查过了，这里再整份过一遍：不能存下一份启动不了的组织。
    let mut whole = draft.effective(&draft.config);
    whole.router = router.clone().unwrap_or_else(|| host.base.router.clone());
    whole
        .validate()
        .map_err(|e| format!("导入以后的组织不合法，没有导入：{e}"))?;

    let report = Report {
        name: one_line(&pack.manifest.name),
        source: id.clone(),
        exported_ms: pack.manifest.exported_ms,
        kernel: one_line(&pack.manifest.kernel),
        previous_ms: sources.get(&id).map(|s| s.imported_ms),
        roles: role_views(pack, &whole),
        schedules: pack.org.schedules.len(),
        context: None,
        missing_tools: pack
            .org
            .tool_needs
            .iter()
            .filter(|n| super::needs::missing(n, host.servers))
            .cloned()
            .collect(),
        left_out: pack.manifest.left_out.iter().take(200).map(|s| one_line(s)).collect(),
        items: draft.items,
        missing_prices: draft.missing_prices,
        skipped: draft.skipped,
        notes: draft.notes,
    };
    Ok(Plan {
        report,
        overlay: draft.overlay,
        router,
        memory,
        sources,
        id,
        source: Source {
            name: one_line(&pack.manifest.name),
            imported_ms: ip_core::now_ms(),
            items: draft.hashes,
            context: source.context,
            tool_needs: pack.org.tool_needs.clone(),
        },
    })
}

fn role_views(pack: &Pack, effective: &Config) -> Vec<RoleView> {
    let uses: HashMap<&str, &ip_core::Role> = effective.roles.iter().map(|r| (r.id.as_str(), r)).collect();
    pack.org
        .roles
        .iter()
        .map(|r| {
            let agents = || pack.org.agents.iter().filter(|a| a.role == r.id);
            RoleView {
                id: r.id.clone(),
                name: r.name.clone().unwrap_or_else(|| r.id.clone()),
                description: r.description.clone(),
                model: r.model.default.clone(),
                uses: uses
                    .get(r.id.as_str())
                    .map_or_else(String::new, |u| u.model.default.clone()),
                budget_per_day_usd: r.budget_per_day_usd,
                agents: agents().count(),
                agents_with_tools: agents().filter(|a| a.tools).count(),
            }
        })
        .collect()
}

/// 边算边攒的结果。每加一项都确认整份配置还合法，不合法就不加那一项。
struct Draft<'a> {
    host: &'a Host<'a>,
    choices: &'a Choices,
    /// 上次导入时记下的。
    previous: BTreeMap<String, Hashes>,
    overlay: Overlay,
    /// ip.yaml 加上 `overlay`。
    config: Config,
    items: Vec<Item>,
    hashes: BTreeMap<String, Hashes>,
    skipped: Vec<Ignored>,
    notes: Vec<String>,
    missing_prices: Vec<MissingPrice>,
}

impl Draft<'_> {
    /// 这一项用不用包里的。`local` 是本机现在的，没有时是 `None`。
    fn decide(&mut self, key: &str, title: String, pack: &Value, local: Option<&Value>) -> bool {
        let last = self.previous.get(key);
        let theirs = hash(pack);
        let mine = local.map(hash);
        let pack_changed = last.is_none_or(|l| l.pack != theirs);
        let state = match (&mine, last) {
            (None, None) => State::New,
            (None, Some(_)) => State::Removed,
            (Some(mine), _) if *mine == theirs => State::Same,
            (Some(mine), Some(last)) if *mine == last.local && pack_changed => State::Update,
            (Some(mine), Some(last)) if *mine == last.local => State::Same,
            (Some(_), _) if !pack_changed => State::Kept,
            (Some(_), _) => State::Conflict,
        };
        // 删掉的那项包里没变过的话，上次已经问过了，不再问。
        let state = match (state, last) {
            (State::Removed, Some(last)) if last.local.is_empty() && !pack_changed => State::Kept,
            (state, _) => state,
        };
        let asked = matches!(state, State::Conflict | State::Removed);
        let take = match state {
            State::New | State::Update => true,
            _ => asked && self.choices.take.contains(key),
        };
        // 记下这一版包里的样子：人已经选了留本机的，同一版再导入时不再问。
        let local = match state {
            State::Same => mine.unwrap_or_default(),
            State::Removed => String::new(),
            _ => last.map(|l| l.local.clone()).unwrap_or_default(),
        };
        self.hashes.insert(key.to_string(), Hashes { pack: theirs, local });
        self.items.push(Item {
            key: key.to_string(),
            title,
            state,
            take,
        });
        take
    }

    /// 写进去了：记下写进本机的样子。它可能和包里的不完全一样（比如不当协调员）。
    fn wrote(&mut self, key: &str, local: &Value) {
        if let Some(h) = self.hashes.get_mut(key) {
            h.local = hash(local);
        }
    }

    /// 刚决定要用的这一项其实加不上。
    fn skip(&mut self, key: &str, why: impl Into<String>) {
        match self.previous.get(key) {
            Some(h) => self.hashes.insert(key.to_string(), h.clone()),
            None => self.hashes.remove(key),
        };
        let Some(item) = self.items.iter_mut().rev().find(|i| i.key == key) else {
            return;
        };
        item.state = State::Skipped;
        item.take = false;
        self.skipped.push(Ignored {
            what: item.title.clone(),
            why: why.into(),
        });
    }

    /// 启动时实际生效的样子：换上本机有的模型。只用来算，存下的照包里写的。
    fn effective(&self, config: &Config) -> Config {
        let mut c = config.clone();
        c.fall_back_to_default_model();
        c
    }

    /// 换上新的改动，不合法就不换。路由和定时任务各自单独查，这里不带。
    fn try_overlay(&mut self, next: Overlay) -> Result<(), String> {
        let config = next.apply(self.host.base);
        let mut check = self.effective(&config);
        check.router = RouterSpec::default();
        check.schedules.clear();
        check.validate().map_err(|e| e.to_string())?;
        self.overlay = next;
        self.config = config;
        Ok(())
    }

    fn prompts(&mut self, pack: &Pack) {
        let text = |s: &str| (!s.trim().is_empty()).then(|| Value::from(s));
        if let Some(theirs) = text(&pack.org.org_prompt) {
            let mine = text(&self.config.org_prompt);
            if self.decide("org_prompt", "组织提示词".into(), &theirs, mine.as_ref()) {
                self.overlay.org_prompt = Some(pack.org.org_prompt.clone());
                self.wrote("org_prompt", &theirs);
            }
        }
        if let Some(offset) = &pack.org.utc_offset {
            let theirs = Value::from(offset.as_str());
            let mine = self.config.utc_offset.as_deref().map(Value::from);
            if self.decide(
                "utc_offset",
                format!("时区 {}", one_line(offset)),
                &theirs,
                mine.as_ref(),
            ) {
                let mut next = self.overlay.clone();
                next.utc_offset = Some(offset.clone());
                match self.try_overlay(next) {
                    Ok(()) => self.wrote("utc_offset", &theirs),
                    Err(why) => self.skip("utc_offset", why),
                }
            }
        }
        self.config = self.overlay.apply(self.host.base);
    }

    fn roles(&mut self, pack: &Pack) {
        for theirs in &pack.org.roles {
            let key = format!("role/{}", theirs.id);
            let title = format!("岗位 {}", one_line(theirs.name.as_deref().unwrap_or(&theirs.id)));
            let mine = self.config.roles.iter().find(|r| r.id.as_str() == theirs.id).cloned();
            let mine_json = mine.as_ref().map(|r| json(&export::role(r)));
            if !self.decide(&key, title.clone(), &json(theirs), mine_json.as_ref()) {
                continue;
            }
            let mut role = role_from(theirs);
            // 只能有一个协调员：本机已经有别的岗位是，就按普通岗位导入。
            if role.coordinator
                && let Some(other) = self.config.roles.iter().find(|r| r.coordinator && r.id != role.id)
            {
                role.coordinator = false;
                self.notes.push(format!(
                    "{title} 在来源那里是协调员；这里已经有协调员 {}，按普通岗位导入",
                    other.display_name()
                ));
            }
            // 包不能放宽权限：本机要求做完验收的，不能被包关掉。
            if mine.is_some_and(|m| m.approve_completion) && !role.approve_completion {
                role.approve_completion = true;
                self.notes.push(format!("{title} 做完要人验收，这一条留着没改"));
            }
            if role.budget_per_day_usd.is_some()
                && let Some(model) = self.unpriced(&role)
            {
                self.missing_prices.push(MissingPrice {
                    role: role.id.to_string(),
                    model,
                });
            }
            let mut next = self.overlay.clone();
            next.removed_roles.retain(|r| r != role.id.as_str());
            next.roles.retain(|r| r.id != role.id);
            next.roles.push(role.clone());
            match self.try_overlay(next) {
                Ok(()) => self.wrote(&key, &json(&export::role(&role))),
                Err(why) => self.skip(&key, why),
            }
        }
    }

    /// 这个岗位在本机实际用的模型里，第一个没有价格的。
    fn unpriced(&self, role: &ip_core::Role) -> Option<String> {
        let mut c = self.config.clone();
        c.roles = vec![ip_core::Role {
            budget_per_day_usd: None,
            ..role.clone()
        }];
        c.agents.retain(|a| a.role == role.id.as_str());
        let c = self.effective(&c);
        let model = &c.roles.first()?.model;
        let used = std::iter::once(&model.default)
            .chain(model.escalate.as_ref())
            .chain(c.agents.iter().filter_map(|a| a.model.as_ref()));
        used.into_iter().find(|m| c.price(m).is_none()).cloned()
    }

    fn agents(&mut self, pack: &Pack) {
        // 组长排在小兵前面：小兵要先有组长才加得上。
        let (leads, subs): (Vec<_>, Vec<_>) = pack.org.agents.iter().partition(|a| a.lead.is_none());
        for theirs in leads.into_iter().chain(subs) {
            let key = format!("agent/{}", theirs.id);
            let title = format!("员工 {}", one_line(&theirs.name));
            let mine = self.config.agents.iter().find(|a| a.id == theirs.id);
            let mine = mine.map(|a| json(&export::agent(a)));
            if !self.decide(&key, title, &json(theirs), mine.as_ref()) {
                continue;
            }
            if theirs.name.trim().is_empty() {
                self.skip(&key, "没有名字");
                continue;
            }
            let mut agent = agent_from(theirs);
            // 小兵单独换的模型没有价格、岗位又有预算时，用岗位的模型。
            if let Some(model) = &agent.model {
                let budgeted = self
                    .effective(&self.config)
                    .roles
                    .iter()
                    .any(|r| r.id.as_str() == agent.role && r.budget_per_day_usd.is_some());
                let mut c = self.config.clone();
                c.agents = vec![AgentConfig {
                    model: Some(model.clone()),
                    ..blank_agent(&agent.id, &agent.role)
                }];
                let c = self.effective(&c);
                let priced = c.agents[0].model.as_ref().is_none_or(|m| c.price(m).is_some());
                if budgeted && !priced {
                    self.notes.push(format!(
                        "员工 {} 的模型 {} 在这里没有价格，改用岗位的模型",
                        agent.id,
                        one_line(model)
                    ));
                    agent.model = None;
                }
            }
            let mut next = self.overlay.clone();
            next.removed_agents.retain(|a| *a != agent.id);
            next.agents.retain(|a| a.id != agent.id);
            next.agents.push(agent.clone());
            match self.try_overlay(next) {
                Ok(()) => {
                    let now = self.config.agents.iter().find(|a| a.id == agent.id);
                    let now = now.map(|a| json(&export::agent(a))).unwrap_or_default();
                    self.wrote(&key, &now);
                }
                Err(why) => self.skip(&key, why),
            }
        }
    }

    fn schedules(&mut self, pack: &Pack) {
        let mut added = 0;
        for theirs in &pack.org.schedules {
            let key = format!("schedule/{}", theirs.id);
            let title = format!("定时任务 {}", one_line(&theirs.id));
            let spec = schedule_from(theirs);
            // 省略的字段先补上默认值再比。
            let theirs = json(&export::schedule(&spec));
            let mine = self.config.schedules.iter().find(|s| s.id == spec.id);
            let mine = mine.map(|s| json(&export::schedule(s)));
            if !self.decide(&key, title, &theirs, mine.as_ref()) {
                continue;
            }
            let mut check = self.config.clone();
            check.schedules = vec![spec.clone()];
            if let Err(why) = check.schedules() {
                self.skip(&key, why.to_string());
                continue;
            }
            self.overlay.removed_schedules.retain(|s| *s != spec.id);
            self.overlay.schedules.retain(|s| s.id != spec.id);
            self.overlay.schedules.push(spec);
            self.config = self.overlay.apply(self.host.base);
            self.wrote(&key, &theirs);
            added += 1;
        }
        if added > 0 {
            self.notes
                .push(format!("{added} 个定时任务导入后停着，要用的到“定时任务”里打开"));
        }
    }

    /// 合并路由规则：本机的顺序不变，新的排在后面。没有要改的返回 `None`。
    fn router(&mut self, pack: &Pack, current: &RouterSpec) -> Option<RouterSpec> {
        let theirs = pack.router.as_ref()?;
        let mut spec = current.clone();
        let org = self.config.org();
        let agents: Vec<ip_core::Agent> = self.config.agents.iter().map(AgentConfig::agent).collect();
        let check = |spec: RouterSpec| Router::new(spec, &org, &agents).map(|_| ()).map_err(|e| e.to_string());
        for rule in &theirs.rules {
            let key = format!("rule/{}", rule.id);
            let title = format!("路由规则 {}", one_line(&rule.id));
            let mine = spec.rules.iter().position(|r| r.id.trim() == rule.id.trim());
            let mine_json = mine.map(|i| json(&spec.rules[i]));
            if !self.decide(&key, title, &json(rule), mine_json.as_ref()) {
                continue;
            }
            let alone = RouterSpec {
                rules: vec![rule.clone()],
                ..RouterSpec::default()
            };
            if let Err(why) = check(alone) {
                self.skip(&key, why);
                continue;
            }
            match mine {
                Some(i) => spec.rules[i] = rule.clone(),
                None => spec.rules.push(rule.clone()),
            }
            self.wrote(&key, &json(rule));
        }
        if theirs.fallback != Fallback::Ask {
            let mine = (spec.fallback != Fallback::Ask).then(|| json(&spec.fallback));
            let value = json(&theirs.fallback);
            if self.decide("router/fallback", "没有规则命中时交给谁".into(), &value, mine.as_ref()) {
                let alone = RouterSpec {
                    fallback: theirs.fallback.clone(),
                    ..RouterSpec::default()
                };
                match check(alone) {
                    Ok(()) => {
                        spec.fallback = theirs.fallback.clone();
                        self.wrote("router/fallback", &value);
                    }
                    Err(why) => self.skip("router/fallback", why),
                }
            }
        }
        if let Some(semantic) = &theirs.semantic {
            let mine = spec.semantic.as_ref().map(json);
            let value = json(semantic);
            if self.decide("router/semantic", "按意思分派".into(), &value, mine.as_ref()) {
                let alone = RouterSpec {
                    semantic: Some(semantic.clone()),
                    ..RouterSpec::default()
                };
                // 端点不在时启动的那一步会换成默认模型；没有默认模型才用不了。
                let known = self.config.default_model.is_some()
                    || semantic
                        .model
                        .split_once('/')
                        .is_some_and(|(ep, _)| self.config.endpoints.contains_key(ep));
                match check(alone) {
                    Ok(()) if known => {
                        spec.semantic = Some(semantic.clone());
                        self.wrote("router/semantic", &value);
                    }
                    Ok(()) => self.skip(
                        "router/semantic",
                        format!("它用的模型 {} 这里没有，规则没命中时问你", one_line(&semantic.model)),
                    ),
                    Err(why) => self.skip("router/semantic", why),
                }
            }
        }
        (spec != *current).then_some(spec)
    }

    async fn memory(&mut self, pack: &Pack) -> Result<Vec<(String, Value)>, String> {
        let mut out = Vec::new();
        let now = ip_core::now_ms();
        for (role, theirs) in &pack.memory {
            let id = RoleId::from(role.as_str());
            let known = self.config.roles.iter().find(|r| r.id == id);
            let name = known.map(|r| one_line(r.display_name()));
            for (layer, key, what, text) in [
                (Layer::Notes, "notes", "决策者笔记", &theirs.notes),
                (Layer::Summary, "summary", "岗位记忆", &theirs.summary),
            ] {
                let Some(text) = text.as_ref().map(|t| t.text.trim()).filter(|t| !t.is_empty()) else {
                    continue;
                };
                let key = format!("{key}/{role}");
                let title = format!("{} 的{what}", name.as_deref().unwrap_or(role));
                let mine = memory::get(self.host.store, layer, &id)
                    .await
                    .map_err(|e| e.to_string())?;
                let mine = mine.map(|e| Value::from(e.text));
                let value = Value::from(text);
                if !self.decide(&key, title, &value, mine.as_ref()) {
                    continue;
                }
                if name.is_none() {
                    self.skip(&key, "这个岗位没有导入");
                    continue;
                }
                out.push(memory::setting(layer, &id, text, now).map_err(|e| e.to_string())?);
                self.wrote(&key, &value);
            }
        }
        Ok(out)
    }

    /// 上次导入过、这次包里没有了的，本机还在的列出来。
    fn gone(&mut self) {
        let seen: HashSet<&str> = self.items.iter().map(|i| i.key.as_str()).collect();
        let mut gone = Vec::new();
        for key in self.previous.keys().filter(|k| !seen.contains(k.as_str())) {
            let Some((kind, id)) = key.split_once('/') else {
                continue;
            };
            let title = match kind {
                "role" => self
                    .config
                    .roles
                    .iter()
                    .find(|r| r.id.as_str() == id)
                    .map(|r| format!("岗位 {}", one_line(r.display_name()))),
                "agent" => self
                    .config
                    .agents
                    .iter()
                    .find(|a| a.id == id)
                    .map(|a| format!("员工 {}", one_line(&a.name))),
                "schedule" => self
                    .config
                    .schedules
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| format!("定时任务 {}", one_line(&s.id))),
                _ => None,
            };
            if let Some(title) = title {
                gone.push(Item {
                    key: key.clone(),
                    title,
                    state: State::Gone,
                    take: false,
                });
            }
        }
        self.items.extend(gone);
    }
}

fn json<T: Serialize>(value: &T) -> Value {
    // 都是自己的类型，键是字符串，不会失败。
    serde_json::to_value(value).unwrap_or_default()
}

/// 内容的哈希。空的、false 的字段不算：以后给包加了可以省略的字段，老的哈希还对得上。
fn hash(value: &Value) -> String {
    fn slim(value: &Value) -> Option<Value> {
        match value {
            Value::Null | Value::Bool(false) => None,
            Value::String(s) if s.is_empty() => None,
            Value::Array(a) if a.is_empty() => None,
            Value::Array(a) => Some(a.iter().map(|v| slim(v).unwrap_or_default()).collect()),
            Value::Object(o) => {
                let sorted: BTreeMap<&String, Value> = o.iter().filter_map(|(k, v)| Some((k, slim(v)?))).collect();
                (!sorted.is_empty()).then(|| sorted.into_iter().map(|(k, v)| (k.clone(), v)).collect())
            }
            other => Some(other.clone()),
        }
    }
    let bytes = slim(value).unwrap_or_default().to_string();
    Sha256::digest(bytes.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn role_from(r: &ip_pack::Role) -> ip_core::Role {
    ip_core::Role {
        id: RoleId::from(r.id.as_str()),
        name: r.name.clone(),
        squad_name: r.squad_name.clone(),
        description: r.description.clone(),
        model: ip_core::ModelSlot {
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

fn agent_from(a: &ip_pack::Agent) -> ConsoleAgent {
    ConsoleAgent {
        id: a.id.clone(),
        role: a.role.clone(),
        name: one_line(&a.name),
        tools: a.tools,
        celestial_style: a.celestial_style.clone(),
        lead: a.lead.clone(),
        lifecycle: ip_core::Lifecycle::Persistent,
        specialty: a.specialty.clone(),
        charm_style: a.charm_style.clone(),
        charm_tone: a.charm_tone.clone(),
        model: a.model.clone(),
    }
}

fn blank_agent(id: &str, role: &str) -> AgentConfig {
    AgentConfig {
        id: id.into(),
        role: role.into(),
        name: String::new(),
        tools: false,
        workspace: None,
        celestial_style: None,
        lead: None,
        lifecycle: ip_core::Lifecycle::Persistent,
        specialty: None,
        charm_style: None,
        charm_tone: None,
        model: None,
    }
}

/// 导入的定时任务一律停着（S-9）。
fn schedule_from(s: &ip_pack::Schedule) -> ScheduleSpec {
    ScheduleSpec {
        id: s.id.clone(),
        description: s.description.clone(),
        cron: s.cron.clone(),
        utc_offset: s.utc_offset.clone().unwrap_or_else(|| "+00:00".into()),
        to: s.to.as_ref().map(|t| ip_router::Target {
            role: RoleId::from(t.role.as_str()),
            agent: t.agent.as_deref().map(ip_core::AgentId::from),
            escalate: t.escalate,
        }),
        text: s.text.clone(),
        enabled: false,
        retries: s.retries.unwrap_or(crate::schedule::DEFAULT_RETRIES),
    }
}
