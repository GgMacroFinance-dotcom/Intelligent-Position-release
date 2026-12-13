//! 节点表和加入码（D-68），存在设置表里（`nodes`、`node_invites` 两个键），数量很少，整份读写。
//!
//! 和设备配对（`devices.rs`）一样：
//! - 加入码只给一次，库里只存 SHA-256(加入码 id + ":" + 加入码)；节点令牌只存 SHA-256。
//! - 节点表只有总控进程写（串行）；加入码 `ip node invite` 也会写，所以“只能用一次”不靠删掉加入码保证，
//!   而是看有没有节点已经用过这个加入码的 id。
//! - 一个有效期内猜错太多次，作废所有待用的加入码。

use ip_store::Store;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::node_wire::{JOIN_CODE_PREFIX, JOIN_TTL_MS, NODE_TOKEN_PREFIX, NodeInfo, NodeInvite, NodeState};

pub(super) const NODES_KEY: &str = "nodes";
pub(super) const INVITES_KEY: &str = "node_invites";
/// 一个有效期内最多猜错几次；再错就作废所有待用的加入码。
pub(super) const MAX_FAILED_JOINS: usize = 10;
/// 节点名、标签最长几个字。
const MAX_NAME_CHARS: usize = 40;
/// 一个节点最多几个标签。
const MAX_LABELS: usize = 16;
/// 节点报上来的主机名、版本号最多留几个字。
const MAX_REPORTED_CHARS: usize = 100;

/// 节点表里的一条。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct NodeRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub labels: Vec<String>,
    pub token_sha256: String,
    pub joined_at_ms: i64,
    pub last_seen_ms: i64,
    /// 用的是哪个加入码（的 id）。同一个加入码只能换一次。
    pub invite_id: String,
    /// 节点最近一次报的主机名、程序版本、员工数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<u32>,
}

impl NodeRecord {
    /// 控制台看到的样子。`state` 不是离线时，最后在线时间就是 `now_ms`。
    pub fn info(&self, state: NodeState, now_ms: i64) -> NodeInfo {
        NodeInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            labels: self.labels.clone(),
            state,
            is_hub: false,
            joined_at_ms: self.joined_at_ms,
            last_seen_ms: if state == NodeState::Offline {
                self.last_seen_ms
            } else {
                now_ms.max(self.last_seen_ms)
            },
            version: self.version.clone(),
            hostname: self.hostname.clone(),
            agents: self.agents,
            status: None,
        }
    }
}

/// 待用的加入码。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Invite {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub labels: Vec<String>,
    /// SHA-256(id + ":" + 加入码)。
    pub code_sha256: String,
    pub expires_ms: i64,
}

/// 换令牌失败的原因，原样回给节点。
#[derive(Debug, PartialEq, Eq)]
pub enum JoinError {
    /// 加入码不对、过期或已经用过。
    Invalid,
    /// 猜错太多次，待用的加入码都作废了。
    TooManyAttempts,
    Store(String),
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => f.write_str("加入码不对、已过期或已经用过，请在总控上重新生成"),
            Self::TooManyAttempts => f.write_str("加入码猜错次数太多，待用的加入码都已作废，请在总控上重新生成"),
            Self::Store(e) => write!(f, "读写节点表失败：{e}"),
        }
    }
}

/// 生成一个加入码并存进库，返回只出现这一次的加入码。调用方负责串行化（总控里拿着写锁；CLI 是另一个进程）。
pub(super) async fn create_invite(
    store: &Store,
    name: &str,
    labels: Vec<String>,
    public_url: Option<&str>,
    now_ms: i64,
) -> Result<NodeInvite, String> {
    let name = clean_name(name)?;
    let labels = clean_labels(labels)?;
    let command_base = public_url.map(crate::node_wire::base_url).transpose()?;
    let mut invites = live_invites(store, now_ms).await?;
    // 128 位随机数，不会撞上别的加入码。
    let code = format!("{JOIN_CODE_PREFIX}{}", uuid::Uuid::new_v4().simple());
    let id = format!("ninv_{}", uuid::Uuid::now_v7().simple());
    let expires_ms = now_ms + JOIN_TTL_MS;
    invites.push(Invite {
        id: id.clone(),
        name: name.clone(),
        labels: labels.clone(),
        code_sha256: code_hash(&id, &code),
        expires_ms,
    });
    put(store, INVITES_KEY, &invites).await?;
    let command = command_base.map(|base| format!("ip node join {base} {code}"));
    Ok(NodeInvite {
        code,
        name,
        labels,
        expires_ms,
        command,
    })
}

/// 在库里找加入码对得上、没过期、没被用过的那个。
pub(super) fn find_invite<'a>(invites: &'a [Invite], records: &[NodeRecord], code: &str) -> Option<&'a Invite> {
    if !valid_code(code) {
        return None;
    }
    invites
        .iter()
        .find(|i| i.code_sha256 == code_hash(&i.id, code) && !records.iter().any(|r| r.invite_id == i.id))
}

/// 新节点：令牌只在返回值里出现一次，记录里只有它的哈希。
pub(super) fn new_record(invite: &Invite, hostname: Option<&str>, now_ms: i64) -> (NodeRecord, String) {
    let token = new_token();
    let record = NodeRecord {
        id: format!("node_{}", uuid::Uuid::now_v7().simple()),
        name: invite.name.clone(),
        labels: invite.labels.clone(),
        token_sha256: sha256_hex(token.as_bytes()),
        joined_at_ms: now_ms,
        last_seen_ms: now_ms,
        invite_id: invite.id.clone(),
        hostname: hostname.and_then(clean_reported),
        version: None,
        agents: None,
    };
    (record, token)
}

/// 节点令牌对应的哈希；不是节点令牌的样子时没有。
pub(super) fn token_hash(token: &str) -> Option<String> {
    token
        .starts_with(NODE_TOKEN_PREFIX)
        .then(|| sha256_hex(token.as_bytes()))
}

/// 节点令牌：约 244 位随机数。
fn new_token() -> String {
    format!(
        "{NODE_TOKEN_PREFIX}{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn valid_code(code: &str) -> bool {
    code.strip_prefix(JOIN_CODE_PREFIX)
        .is_some_and(|hex| hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn code_hash(invite_id: &str, code: &str) -> String {
    sha256_hex(format!("{invite_id}:{code}").as_bytes())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("节点名不能为空".into());
    }
    if name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(format!("节点名最多 {MAX_NAME_CHARS} 个字，不能有换行等控制字符"));
    }
    Ok(name.to_string())
}

/// 去掉首尾空白、去重（保留先出现的顺序）。
pub(super) fn clean_labels(labels: Vec<String>) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::with_capacity(labels.len());
    for label in labels {
        let label = label.trim();
        if label.is_empty() {
            return Err("标签不能为空".into());
        }
        if label.chars().count() > MAX_NAME_CHARS || label.chars().any(char::is_control) {
            return Err(format!("标签最多 {MAX_NAME_CHARS} 个字，不能有换行等控制字符"));
        }
        if !out.iter().any(|l| l == label) {
            out.push(label.to_string());
        }
    }
    if out.len() > MAX_LABELS {
        return Err(format!("一个节点最多 {MAX_LABELS} 个标签"));
    }
    Ok(out)
}

/// 节点报上来、只用来显示的文字（主机名、版本号）：去掉控制字符，截短，空的不要。
pub(super) fn clean_reported(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_REPORTED_CHARS)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub(super) async fn records(store: &Store) -> Result<Vec<NodeRecord>, String> {
    get(store, NODES_KEY).await
}

pub(super) async fn live_invites(store: &Store, now_ms: i64) -> Result<Vec<Invite>, String> {
    let mut invites: Vec<Invite> = get(store, INVITES_KEY).await?;
    invites.retain(|i| i.expires_ms > now_ms);
    Ok(invites)
}

async fn get<T: serde::de::DeserializeOwned>(store: &Store, key: &str) -> Result<Vec<T>, String> {
    match store.setting(key).await.map_err(|e| e.to_string())? {
        Some(v) => serde_json::from_value(v).map_err(|e| format!("设置 {key} 格式不对：{e}")),
        None => Ok(Vec::new()),
    }
}

pub(super) async fn put<T: Serialize>(store: &Store, key: &str, value: &T) -> Result<(), String> {
    let v = serde_json::to_value(value).map_err(|e| e.to_string())?;
    store.put_setting(key, v).await.map(|_| ()).map_err(|e| e.to_string())
}
