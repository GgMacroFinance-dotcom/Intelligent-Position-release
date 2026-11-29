//! 组织定义：岗位和数字员工。由人写 YAML，方案文档"自动路由机制"一节有示例。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{AgentId, RoleId};

/// 一个组织的全部岗位定义。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct OrgSpec {
    #[serde(default)]
    pub roles: Vec<Role>,
}

/// 一个岗位。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Role {
    pub id: RoleId,
    /// 显示名；省略时用 id。
    #[serde(default)]
    pub name: Option<String>,
    /// 小组的正式名称（`docs/ip/m2-spec.md` D-60），App 顶部的小组卷帘用，如“宏观研究组”。省略时 App 用显示名加“组”。
    /// 只给人看，不进提示词。没写时不出现在协议里。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub squad_name: Option<String>,
    /// 职责说明，也是语义路由比对的文本。
    pub description: String,
    pub model: ModelSlot,
    /// 每日模型费用上限（美元）。
    #[serde(default)]
    pub budget_per_day_usd: Option<f64>,
    /// 协调层岗位：接没有明确归属的需求，拆成任务派给执行岗位（App 星图中心的太阳）。最多一个岗位标这一项。
    /// 只是标记，不改这个岗位的工具和提示词。是 false 时不出现在协议里，旧主机也一样没有。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub coordinator: bool,
    /// 派给这个岗位员工的任务，做完都要人验收（`docs/ip/m2-spec.md` D-41）。是 false 时不出现在协议里。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub approve_completion: bool,
    /// 这个岗位的员工有 `update_plan` 工具，开工先列计划、做一步报一步，主机按计划估进度（`docs/ip/m2-spec.md` D-45）。
    /// 每个任务多几次工具调用，所以按岗位开。是 false 时不出现在协议里。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub report_plan: bool,
    /// 这个岗位的组长有 `spawn_sub_agent` 工具，能自己派临时小兵做一段子任务（`docs/ip/m2-spec.md` D-59）。
    /// 每个小兵是一位新员工、从零读任务说明，会多花钱，所以按岗位开，默认关。是 false 时不出现在协议里。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub spawn_sub_agents: bool,
    /// 每位组长同时最多几个临时小兵；省略时 [`DEFAULT_MAX_SUB_AGENTS`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_sub_agents: Option<u32>,
}

/// 每位组长同时最多几个临时小兵，岗位没写 `max_sub_agents` 时用（维护者 2026-11-28 定）。
pub const DEFAULT_MAX_SUB_AGENTS: u32 = 3;

impl Role {
    /// 每位组长同时最多几个临时小兵。
    pub fn sub_agent_limit(&self) -> u32 {
        self.max_sub_agents.unwrap_or(DEFAULT_MAX_SUB_AGENTS)
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// 岗位使用的模型。名字的格式是 `<端点>/<模型>`，本地岗位模型写成 `local/<基座>+<LoRA>`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ModelSlot {
    pub default: String,
    /// 高难度或高风险任务升级到的模型。
    #[serde(default)]
    pub escalate: Option<String>,
}

/// 一个数字员工：某个岗位的一个实例。
///
/// 组长麾下的执行小兵也是一位员工，多带 `lead`（`docs/ip/sub-agents-design.md`，`docs/ip/m2-spec.md` D-50）：
/// 和组长同一个岗位，只给组长和人派活，路由、“岗位里最空闲的员工”和别人的同事名单都不算他。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct Agent {
    pub id: AgentId,
    pub role: RoleId,
    pub name: String,
    /// App 星图上用哪种天体画他（`CELESTIAL_STYLES` 之一，`docs/ip/m2-spec.md` D-42）；没写时 App 按 id 自己挑。
    /// 太阳留给协调员，不能选。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub celestial_style: Option<String>,
    /// 归哪位组长管（D-50）。为空就是普通员工；有值的是组长麾下的小兵，只有两层。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lead: Option<AgentId>,
    /// 常驻还是临时（D-50）。常驻时不出现在协议里。
    #[serde(default, skip_serializing_if = "Lifecycle::is_persistent")]
    #[ts(as = "Option<Lifecycle>", optional)]
    pub lifecycle: Lifecycle,
    /// 小兵的专项职责，一两句话，写在系统提示词的岗位说明后面（D-50）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub specialty: Option<String>,
    /// App 星图上小兵的石雕形态（`CHARM_STYLES` 之一，D-50），只给 App 画图用。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub charm_style: Option<String>,
    /// 石雕材质（`CHARM_TONES` 之一，D-50），只给 App 画图用。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub charm_tone: Option<String>,
    /// 换掉岗位的默认模型（`<端点>/<模型>`，D-50）；只有小兵能写。升级模型照旧用岗位的，花的钱照旧记在岗位上。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// 只读（`docs/ip/m2-spec.md` D-53）：有没有 shell 和文件工具。这一项和下面两项是主机列员工时
    /// （`list_agents`、`org_changed`）按他实际拿到的填的，别处带进来的值会被换掉；没有时协议里不带。
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(as = "Option<bool>", optional)]
    pub tools_enabled: bool,
    /// 只读（D-53）：这位员工的每一轮交给哪种外部引擎（如 `codex`）；用内置循环时不带。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub engine_kind: Option<String>,
    /// 只读（D-53）：他的岗位能用的外部 MCP 服务器名，按名字排；连没连上都算，一个都没有时不带。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub mcp_servers: Vec<String>,
}

impl Agent {
    /// 是组长麾下的小兵吗。
    pub fn is_sub_agent(&self) -> bool {
        self.lead.is_some()
    }
}

/// 小兵是常驻的，还是组长拆活时临时派的（D-50）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Lifecycle {
    #[default]
    Persistent,
    /// 做完就收起（第 4 步的 `spawn_sub_agent`）。
    Ephemeral,
}

impl Lifecycle {
    pub fn is_persistent(&self) -> bool {
        *self == Lifecycle::Persistent
    }
}

/// 小兵能选的石雕形态：石弯月、胖石星、石彗星、石小云（D-50）。
pub const CHARM_STYLES: [&str; 4] = ["crescent", "starlet", "comet", "cloud"];

/// 小兵能选的石雕材质：白石、鎏金（D-50）。
pub const CHARM_TONES: [&str; 2] = ["stone", "gold"];

/// 员工能选的天体形态。太阳（`sun`）留给协调员，不在里面。
pub const CELESTIAL_STYLES: [&str; 9] = [
    "mercury", "venus", "earth", "mars", "jupiter", "saturn", "uranus", "neptune", "star",
];

/// `celestial_style` 合法吗。
pub fn celestial_style_ok(style: &str) -> bool {
    CELESTIAL_STYLES.contains(&style)
}

/// 星图上的固定轨道条数：0 内环、1 中环、2 外环。
pub const ORBIT_TRACKS: u8 = 3;

/// 一位员工被人拖到星图某条轨道上固定住（App 桌面外壳，`docs/ip/m2-spec.md` D-40）。
/// 没固定的员工按紧急度自动排轨，不在这张表里。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct OrbitPin {
    pub agent_id: AgentId,
    /// 0 内环、1 中环、2 外环。
    pub orbit_track: u8,
    /// 放上这条轨道的时间（Unix 毫秒）。满环挤人时，同是人固定的，先放进来的先被挤出去。
    #[ts(type = "number")]
    pub orbit_pinned_at: i64,
}

/// 人没调过重要度的员工，排队时按这个算（`docs/ip/m2-spec.md` D-47）。
pub const DEFAULT_IMPORTANCE: f64 = 0.5;

/// 人在星图上给一位员工调的重要度（星球大小，App 桌面外壳，`docs/ip/m2-spec.md` D-47）。
/// 没调过的员工不在这张表里，排队时按 [`DEFAULT_IMPORTANCE`] 算。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct AgentImportance {
    pub agent_id: AgentId,
    /// 0.0（最小）到 1.0（最大）。
    pub importance: f64,
    /// 人最后一次调的时间（Unix 毫秒），App 排顺位时同重要度的先比它。
    #[ts(type = "number")]
    pub updated_at_ms: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum OrgError {
    #[error("组织定义不是合法的 YAML：{0}")]
    Parse(String),
    #[error("岗位 id 重复：{0}")]
    DuplicateRole(RoleId),
    #[error("岗位 {0} 的 {1} 为空")]
    Empty(RoleId, &'static str),
    #[error("岗位 {0} 的每日预算必须大于 0")]
    BadBudget(RoleId),
    #[error("岗位 {0} 和 {1} 都标了 coordinator，最多只能有一个协调岗位")]
    TwoCoordinators(RoleId, RoleId),
    #[error("岗位 {0} 的 squad_name {1}")]
    BadSquadName(RoleId, &'static str),
}

/// 小组名最多几个字（D-60）：卷帘里一行放得下。
pub const MAX_SQUAD_NAME_CHARS: usize = 24;

impl OrgSpec {
    /// 解析并校验 YAML。
    pub fn from_yaml(text: &str) -> Result<Self, OrgError> {
        let spec: Self = serde_saphyr::from_str(text).map_err(|error| OrgError::Parse(error.to_string()))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), OrgError> {
        let mut seen = HashSet::new();
        let mut coordinator: Option<&RoleId> = None;
        for role in &self.roles {
            if role.id.as_str().trim().is_empty() {
                return Err(OrgError::Empty(role.id.clone(), "id"));
            }
            if !seen.insert(&role.id) {
                return Err(OrgError::DuplicateRole(role.id.clone()));
            }
            if role.description.trim().is_empty() {
                return Err(OrgError::Empty(role.id.clone(), "description"));
            }
            if role.model.default.trim().is_empty() {
                return Err(OrgError::Empty(role.id.clone(), "model.default"));
            }
            if role
                .budget_per_day_usd
                .is_some_and(|budget| budget.is_nan() || budget <= 0.0)
            {
                return Err(OrgError::BadBudget(role.id.clone()));
            }
            if let Some(squad) = &role.squad_name {
                let why = if squad.trim().is_empty() {
                    Some("是空的")
                } else if squad.trim() != squad {
                    Some("前后不能有空白")
                } else if squad.chars().count() > MAX_SQUAD_NAME_CHARS {
                    Some("太长了，最多 24 个字")
                } else if squad.chars().any(char::is_control) {
                    Some("不能有换行等控制字符")
                } else {
                    None
                };
                if let Some(why) = why {
                    return Err(OrgError::BadSquadName(role.id.clone(), why));
                }
            }
            if role.coordinator {
                if let Some(first) = coordinator {
                    return Err(OrgError::TwoCoordinators(first.clone(), role.id.clone()));
                }
                coordinator = Some(&role.id);
            }
        }
        Ok(())
    }

    pub fn role(&self, id: &RoleId) -> Option<&Role> {
        self.roles.iter().find(|role| &role.id == id)
    }

    /// 标了 `coordinator` 的岗位。
    pub fn coordinator(&self) -> Option<&Role> {
        self.roles.iter().find(|role| role.coordinator)
    }
}

impl Role {
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(self.id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
roles:
  - id: chief
    name: 幕僚长
    description: 接需求、拆任务、派活、汇总
    model: { default: anthropic/claude }
    coordinator: true
  - id: finance-ap
    name: 应付会计
    description: 应付账款：发票核对、付款申请
    model: { default: local/qwen-1b+lora-finance-ap, escalate: anthropic/claude }
    budget_per_day_usd: 5
  - id: hr-recruiting
    description: 招聘：筛简历、约面试
    model: { default: deepseek/deepseek-chat }
"#;

    #[test]
    fn parses_the_sample() {
        let spec = OrgSpec::from_yaml(SAMPLE).unwrap();
        assert_eq!(spec.roles.len(), 3);
        assert_eq!(spec.coordinator().map(|r| r.id.as_str()), Some("chief"));
        assert!(!spec.role(&"finance-ap".into()).unwrap().coordinator);
        let ap = spec.role(&"finance-ap".into()).unwrap();
        assert_eq!(ap.display_name(), "应付会计");
        assert_eq!(ap.model.escalate.as_deref(), Some("anthropic/claude"));
        assert_eq!(
            spec.role(&"hr-recruiting".into()).unwrap().display_name(),
            "hr-recruiting"
        );
    }

    #[test]
    fn rejects_duplicates_unknown_fields_and_bad_budgets() {
        let duplicate = "roles:\n  - {id: a, description: x, model: {default: m}}\n  - {id: a, description: y, model: {default: m}}\n";
        assert!(matches!(OrgSpec::from_yaml(duplicate), Err(OrgError::DuplicateRole(_))));
        let unknown = "roles:\n  - {id: a, description: x, model: {default: m}, salary: 1}\n";
        assert!(matches!(OrgSpec::from_yaml(unknown), Err(OrgError::Parse(_))));
        let budget = "roles:\n  - {id: a, description: x, model: {default: m}, budget_per_day_usd: 0}\n";
        assert!(matches!(OrgSpec::from_yaml(budget), Err(OrgError::BadBudget(_))));
        let two = "roles:\n  - {id: a, description: x, model: {default: m}, coordinator: true}\n  - {id: b, description: y, model: {default: m}, coordinator: true}\n";
        assert!(matches!(OrgSpec::from_yaml(two), Err(OrgError::TwoCoordinators(_, _))));
    }

    #[test]
    fn squad_names_are_short_plain_text_and_left_out_when_unset() {
        let with = |squad: &str| {
            format!("roles:\n  - {{id: a, description: x, model: {{default: m}}, squad_name: {squad}}}\n")
        };
        let ok = OrgSpec::from_yaml(&with("宏观研究组")).unwrap();
        assert_eq!(ok.roles[0].squad_name.as_deref(), Some("宏观研究组"));
        for (squad, why) in [
            ("'   '", "是空的"),
            ("' 宏观组'", "前后不能有空白"),
            ("\"宏观\\n组\"", "控制字符"),
            (&"组".repeat(MAX_SQUAD_NAME_CHARS + 1), "太长"),
        ] {
            match OrgSpec::from_yaml(&with(squad)) {
                Err(e @ OrgError::BadSquadName(_, _)) => assert!(e.to_string().contains(why), "{squad}: {e}"),
                other => panic!("{squad}: {other:?}"),
            }
        }
        assert!(OrgSpec::from_yaml(&with(&"组".repeat(MAX_SQUAD_NAME_CHARS))).is_ok());
        // 没写时不出现在 JSON 里，旧客户端看到的和原来一样。
        let json = serde_json::to_value(&OrgSpec::from_yaml(SAMPLE).unwrap().roles).unwrap();
        assert!(json[0].get("squad_name").is_none(), "{json}");
    }

    #[test]
    fn coordinator_is_left_out_of_json_when_false() {
        let spec = OrgSpec::from_yaml(SAMPLE).unwrap();
        let json = serde_json::to_value(&spec.roles).unwrap();
        assert_eq!(json[0]["coordinator"], serde_json::json!(true));
        assert!(json[1].get("coordinator").is_none(), "{json}");
        // 旧主机、旧客户端存下的 JSON 没有这一项：按 false 读。
        let old: Role = serde_json::from_value(serde_json::json!({
            "id": "a", "description": "x", "model": {"default": "m"}
        }))
        .unwrap();
        assert!(!old.coordinator);
    }
}
