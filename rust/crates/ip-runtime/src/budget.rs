//! 岗位每日模型费用：每次调用模型后按价格记账，岗位设了 `budget_per_day_usd` 时，用满就不再调用。
//!
//! 按 UTC 自然日计。账本存在 `settings` 表的 `spend.<日期>` 里，服务重启后当天已花的钱不会清零。
//! 没登记价格的模型不计费（配置校验会要求设了预算的岗位给模型配价格）。
//! 服务端语义分派调用模型的费用记在 [`ROUTING`] 名下，不占任何岗位的预算。
//!
//! 岗位预算紧张（今天用到 [`TIGHT_SHARE`]）时，要升级的那一轮只有协调员和重要度高的员工用升级模型，
//! 其余退回默认模型（D-55）；用满时员工停下，运行时推一次 `role_budget_cap` 的冲突反馈（`budget_cap.rs`）。
//!
//! 同一个账本还按岗位累计当天的 token 用量（输入、其中命中前缀缓存的、输出），存在 `tokens.<日期>` 里，
//! 用来算提示词缓存命中率。它每轮结束时记一次，不参与预算判断；没登记价格的模型也照记。
//!
//! 每一轮做完或失败时还按员工（含小兵）记一份这一轮的费用和 token（`docs/ip/m2-spec.md` D-53），存在
//! `agents.<日期>` 里，只用来显示，不参与预算判断。岗位记忆的提炼、叫停的一轮停之前花的只记在岗位上，
//! 所以一个岗位的员工加起来可能比岗位的少。

use std::collections::HashMap;

use ip_core::{AgentId, RoleId, now_ms};
use ip_models::Usage;
use tokio::sync::Mutex;

use crate::{AgentSpend, RuntimeError};

/// 账本里记语义分派费用的条目名。岗位 id 不会以 `@` 开头。
pub(crate) const ROUTING: &str = "@routing";

/// 岗位今天花到每日预算的这么多就算紧张（`docs/ip/m2-spec.md` D-55，维护者 2026-11-29 定）：
/// 之后要升级的那一轮，只有协调员和重要度不低于 [`KEEP_ESCALATE_IMPORTANCE`] 的员工还用升级模型。
pub const TIGHT_SHARE: f64 = 0.8;
/// 预算紧张时保留升级模型的重要度下限（人在星图上调的，没调过的按 0.5 算，D-55）。
pub const KEEP_ESCALATE_IMPORTANCE: f64 = 0.7;

/// 岗位预算紧张了吗：设了预算、今天已用到 [`TIGHT_SHARE`]。
pub fn is_tight(spent: f64, limit: f64) -> bool {
    limit > 0.0 && spent >= limit * TIGHT_SHARE
}

/// 预算紧张时这位员工还能不能用升级模型（D-55）。重要度按百分比比较，滑块给的 0.69999 也算 70%。
pub fn keeps_escalate(coordinator: bool, importance: f64) -> bool {
    coordinator || importance + 1e-9 >= KEEP_ESCALATE_IMPORTANCE
}

#[derive(Default)]
struct Day {
    /// 自 1970-01-01 起的天数；`None` 表示还没加载。
    day: Option<i64>,
    spent: HashMap<RoleId, f64>,
    tokens: HashMap<RoleId, Usage>,
    agents: HashMap<AgentId, AgentSpend>,
}

/// [`Ledger::today`] 的结果。
pub(crate) struct Today {
    /// `YYYY-MM-DD`（UTC）。
    pub date: String,
    pub spent: HashMap<RoleId, f64>,
    pub tokens: HashMap<RoleId, Usage>,
    pub agents: HashMap<AgentId, AgentSpend>,
}

#[derive(Default)]
pub(crate) struct Ledger {
    inner: Mutex<Day>,
}

impl Ledger {
    /// 这个岗位今天已花的美元。
    pub async fn spent(&self, store: &ip_store::Store, role: &RoleId) -> Result<f64, RuntimeError> {
        let mut day = self.inner.lock().await;
        load_today(&mut day, store).await?;
        Ok(day.spent.get(role).copied().unwrap_or(0.0))
    }

    /// 今天的日期（`YYYY-MM-DD`，UTC）、各条目已花的美元和已用的 token。
    pub async fn today(&self, store: &ip_store::Store) -> Result<Today, RuntimeError> {
        let mut day = self.inner.lock().await;
        load_today(&mut day, store).await?;
        Ok(Today {
            date: date(day.day.unwrap_or_default()),
            spent: day.spent.clone(),
            tokens: day.tokens.clone(),
            agents: day.agents.clone(),
        })
    }

    /// 把一位员工这一轮的费用和 token 累计到他名下，写回存储（D-53）。一分钱没花、一个 token 没用时不写。
    pub async fn record_agent(
        &self,
        store: &ip_store::Store,
        agent: &AgentId,
        usd: f64,
        usage: Usage,
    ) -> Result<(), RuntimeError> {
        if usd <= 0.0 && usage == Usage::default() {
            return Ok(());
        }
        let mut day = self.inner.lock().await;
        load_today(&mut day, store).await?;
        let total = day.agents.entry(agent.clone()).or_default();
        total.usd += usd.max(0.0);
        add(&mut total.tokens, usage);
        let value = serde_json::to_value(
            day.agents
                .iter()
                .map(|(a, s)| (a.to_string(), s))
                .collect::<std::collections::BTreeMap<_, _>>(),
        )
        .map_err(|e| RuntimeError::Invalid(e.to_string()))?;
        store
            .put_setting(agents_key(day.day.unwrap_or_default()), value)
            .await?;
        Ok(())
    }

    /// 把一轮（或一次语义分派）的 token 用量累计到这个条目名下，写回存储。全是 0 时不写。
    pub async fn record_tokens(
        &self,
        store: &ip_store::Store,
        role: &RoleId,
        usage: Usage,
    ) -> Result<(), RuntimeError> {
        if usage == Usage::default() {
            return Ok(());
        }
        let mut day = self.inner.lock().await;
        load_today(&mut day, store).await?;
        add(day.tokens.entry(role.clone()).or_default(), usage);
        let value = serde_json::to_value(
            day.tokens
                .iter()
                .map(|(r, u)| (r.to_string(), *u))
                .collect::<std::collections::BTreeMap<_, _>>(),
        )
        .map_err(|e| RuntimeError::Invalid(e.to_string()))?;
        store
            .put_setting(tokens_key(day.day.unwrap_or_default()), value)
            .await?;
        Ok(())
    }

    /// 记一笔，写回存储。
    pub async fn charge(&self, store: &ip_store::Store, role: &RoleId, usd: f64) -> Result<(), RuntimeError> {
        if usd <= 0.0 {
            return Ok(());
        }
        let mut day = self.inner.lock().await;
        load_today(&mut day, store).await?;
        *day.spent.entry(role.clone()).or_default() += usd;
        let value = serde_json::to_value(
            day.spent
                .iter()
                .map(|(r, v)| (r.to_string(), *v))
                .collect::<std::collections::BTreeMap<_, _>>(),
        )
        .map_err(|e| RuntimeError::Invalid(e.to_string()))?;
        store.put_setting(key(day.day.unwrap_or_default()), value).await?;
        Ok(())
    }
}

async fn load_today(day: &mut Day, store: &ip_store::Store) -> Result<(), RuntimeError> {
    let today = now_ms().div_euclid(86_400_000);
    if day.day == Some(today) {
        return Ok(());
    }
    let saved: HashMap<String, f64> = match store.setting(&key(today)).await? {
        Some(v) => serde_json::from_value(v).unwrap_or_default(),
        None => HashMap::new(),
    };
    let tokens: HashMap<String, Usage> = match store.setting(&tokens_key(today)).await? {
        Some(v) => serde_json::from_value(v).unwrap_or_default(),
        None => HashMap::new(),
    };
    let agents: HashMap<String, AgentSpend> = match store.setting(&agents_key(today)).await? {
        Some(v) => serde_json::from_value(v).unwrap_or_default(),
        None => HashMap::new(),
    };
    day.day = Some(today);
    day.spent = saved.into_iter().map(|(r, v)| (RoleId::from(r.as_str()), v)).collect();
    day.tokens = tokens.into_iter().map(|(r, u)| (RoleId::from(r.as_str()), u)).collect();
    day.agents = agents
        .into_iter()
        .map(|(a, s)| (AgentId::from(a.as_str()), s))
        .collect();
    Ok(())
}

fn add(total: &mut Usage, usage: Usage) {
    total.prompt_tokens = total.prompt_tokens.saturating_add(usage.prompt_tokens);
    total.completion_tokens = total.completion_tokens.saturating_add(usage.completion_tokens);
    total.cached_tokens = total.cached_tokens.saturating_add(usage.cached_tokens);
    total.cache_write_tokens = total.cache_write_tokens.saturating_add(usage.cache_write_tokens);
}

fn key(day: i64) -> String {
    format!("spend.{}", date(day))
}

fn tokens_key(day: i64) -> String {
    format!("tokens.{}", date(day))
}

fn agents_key(day: i64) -> String {
    format!("agents.{}", date(day))
}

/// 天数 → `YYYY-MM-DD`（公历，UTC）。
pub(crate) fn date(days: i64) -> String {
    // Howard Hinnant 的 civil_from_days。
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::date(0), "1970-01-01");
        assert_eq!(super::date(20_402), "2025-11-10");
        assert_eq!(super::date(11_016), "2000-02-29");
    }
}
