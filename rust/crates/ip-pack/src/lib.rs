//! I.P. 包 `.ipctx` 的文件格式（`docs/ip/desktop.md` 第 5 节）：一个 zip，装一个组织能带走的设定。
//!
//! 这里只管读写文件，不碰数据库、不写盘上别的地方。**包一律当不可信的输入**：[`read`] 查完路径、大小、
//! 校验和才交出内容，认不出来的字段忽略并列在 [`Opened::ignored`] 里。导出也用同一套检查，写得出来的一定读得回去。
//!
//! `org.json` 的字段在这里单独定义，不直接用内核的配置类型：给配置加字段时，不会顺手漏进包里，
//! 也不会让包能设置新的东西。

mod path;
mod read;
mod write;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use ip_router::RouterSpec;
use serde::{Deserialize, Serialize};

pub use path::check as check_path;
pub use read::{Opened, read};
pub use write::Finding;

/// 这个程序认识的包格式。改了格式、旧程序读不对的时候才加一。
pub const FORMAT: u32 = 1;
/// 单个文件解开后最大多少字节。
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// 全部文件解开后合计最大多少字节，也是包文件自己的上限。
pub const MAX_TOTAL_BYTES: u64 = 200 * 1024 * 1024;
/// 最多多少个文件。
pub const MAX_FILES: usize = 20_000;

/// `org.json` 最大多少字节。导入时每加一项都要整份查一遍，太大的会把机器拖住。
pub const MAX_ORG_BYTES: usize = 2 * 1024 * 1024;
/// 岗位、员工、定时任务、路由规则、外部工具各最多多少个。
pub const MAX_ENTRIES: usize = 500;

pub(crate) const MANIFEST: &str = "manifest.json";
pub(crate) const ORG: &str = "org.json";
pub(crate) const ROUTER: &str = "router.json";
pub(crate) const MEMORY: &str = "memory/";
pub(crate) const CONTEXT: &str = "context/";

/// 一个包的内容。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pack {
    pub manifest: Manifest,
    pub org: Org,
    /// 路由规则；没有时来源没写。
    pub router: Option<RouterSpec>,
    /// 岗位 id 到这个岗位的记忆。
    pub memory: BTreeMap<String, Memory>,
    /// 团队上下文仓库的当前内容，键是相对 `context/` 的路径。
    pub context: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub format: u32,
    /// 导出时间（毫秒）。
    pub exported_ms: i64,
    /// 来源 id：随机生成，同一个组织每次导出都一样。再导一次时靠它认出是同一个来源。
    pub source: String,
    /// 给人看的名字。
    pub name: String,
    /// 导出它的内核版本。
    pub kernel: String,
    /// 团队上下文仓库的提交号；没带团队上下文时为空。
    pub context_commit: Option<String>,
    /// 除了清单自己以外的每个文件。写包时现算，不用填。
    pub files: BTreeMap<String, FileSum>,
    /// 来源用了、但没有带进包里的东西，给导入的人看。
    pub left_out: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSum {
    /// 小写十六进制。
    pub sha256: String,
    pub size: u64,
}

/// `org.json`。每个字段都写出来（没有值时写 null），读的时候靠这一点认出多余的字段。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Org {
    pub org_prompt: String,
    pub utc_offset: Option<String>,
    pub roles: Vec<Role>,
    pub agents: Vec<Agent>,
    pub schedules: Vec<Schedule>,
    pub tool_needs: Vec<ToolNeed>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Role {
    pub id: String,
    pub name: Option<String>,
    pub squad_name: Option<String>,
    pub description: String,
    pub model: Model,
    pub budget_per_day_usd: Option<f64>,
    pub coordinator: bool,
    pub approve_completion: bool,
    pub report_plan: bool,
    pub spawn_sub_agents: bool,
    pub max_sub_agents: Option<u32>,
}

/// `<端点>/<模型>`。端点只有名字，没有地址和 key。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    pub default: String,
    pub escalate: Option<String>,
}

/// 一位常驻员工。工作目录不带：导入后用本机的默认目录。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Agent {
    pub id: String,
    pub role: String,
    pub name: String,
    pub tools: bool,
    pub celestial_style: Option<String>,
    pub lead: Option<String>,
    pub specialty: Option<String>,
    pub charm_style: Option<String>,
    pub charm_tone: Option<String>,
    pub model: Option<String>,
}

/// 一个定时任务。没有“开着”这一项：导入后一律停着（S-9）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    pub id: String,
    pub description: String,
    pub cron: String,
    pub utc_offset: Option<String>,
    pub to: Option<ScheduleTarget>,
    pub text: String,
    pub retries: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleTarget {
    pub role: String,
    pub agent: Option<String>,
    pub escalate: bool,
}

/// 岗位要用的外部工具。只说要什么，不说怎么启动、连到哪里。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolNeed {
    /// 员工看到的是 `mcp__<id>__<工具>`。
    pub id: String,
    pub roles: Vec<String>,
    pub purpose: String,
    pub tools: Vec<String>,
    /// 只能是 https 链接。
    pub homepage: Option<String>,
}

/// 一个岗位的记忆：只有两层文本，不带来自哪些对话。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// 决策者笔记。
    pub notes: Option<MemoryText>,
    /// 岗位记忆摘要。
    pub summary: Option<MemoryText>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryText {
    pub text: String,
    pub updated_ms: i64,
}

/// 包里有、但不导入的一样东西。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ignored {
    pub what: String,
    pub why: String,
}

/// 读不了或写不了一个包的原因，文字直接给人看。
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PackError {
    #[error("这不是 I.P. 包，或者没下载完整：{0}")]
    NotAPack(String),
    #[error("这个包是更新的版本做的（格式 {0}，这个程序只认到 {FORMAT}），请先升级程序")]
    TooNew(u64),
    #[error("包里的路径 `{0}` 不能用：{1}")]
    BadPath(String, &'static str),
    #[error("包里有两个文件会写到同一个地方：`{0}`")]
    DuplicatePath(String),
    #[error("包里的 `{0}` 是链接或特殊文件，不接受")]
    NotAFile(String),
    #[error("包里的 `{0}` 太大了，单个文件最大 {max} MB", max = MAX_FILE_BYTES / 1024 / 1024)]
    FileTooBig(String),
    #[error("包太大了，解开合计最大 {max} MB", max = MAX_TOTAL_BYTES / 1024 / 1024)]
    TooBig,
    #[error("包里的文件太多了，最多 {MAX_FILES} 个")]
    TooManyFiles,
    #[error("`{0}` 和清单对不上，包可能坏了或被改过")]
    Checksum(String),
    #[error("包里的 `{0}` 不对：{1}")]
    Broken(String, String),
    #[error("读写文件失败：{0}")]
    Io(String),
}

/// 岗位、员工、定时任务的 id：字母、数字、`-` 和 `_`，和内核在线新建时的要求一样。
pub fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
