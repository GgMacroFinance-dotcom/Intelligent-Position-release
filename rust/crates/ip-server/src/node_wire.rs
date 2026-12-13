//! 多节点（`docs/ip/multi-node.md`，`docs/ip/m2-spec.md` D-68）里总控和节点共用的类型和常量。
//!
//! - 控制台、App 只连总控的 `/ws`；请求带 `node` 字段时由总控转给那个节点（[`crate::protocol::Envelope`]）。
//! - 节点用一次性加入码在 `POST /node/join` 换一个节点令牌，之后主动连总控的 `/node`（WebSocket），
//!   带 `Authorization: Bearer <节点令牌>`。节点不开入站端口。
//! - `/node` 上的帧见 [`HubFrame`]（总控 → 节点）和 [`NodeFrame`]（节点 → 总控）。节点的运行时事件按它自己
//!   `/ws` 的事件帧原样发（`{"type":"event","seq":..,"event":{..}}`），总控只取 `seq` 和 `event`，
//!   换成自己的序号、加上 `node` 再推给控制台。
//!
//! 第 1 步做了注册、转发和事件；第 2 步加了节点状态（[`NodeFrame::Status`]，CPU、内存、磁盘，见
//! [`crate::host_status`]）；第 3 步加了节点的通知（[`NodeFrame::Alert`]、[`NodeFrame::Dismiss`]）和
//! `node: "*"` 的汇总请求（[`fanout_allowed`]、[`NodeReply`]）。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::devices::Scope;
use crate::host_status::HostStatus;
use crate::protocol::Request;

/// `/node` 协议版本号，只有不兼容的改动才加一。总控和节点不同时不转发请求，节点页写明要升级哪一边。
pub const NODE_PROTOCOL: u32 = 1;
/// 总控自己作为节点时的 id。请求不带 `node`，或者 `node` 是它，都在总控自己身上处理。
pub const LOCAL_NODE: &str = "local";
/// 节点令牌的前缀，和设备令牌（`ipd_`）区分开。
pub const NODE_TOKEN_PREFIX: &str = "ipn_";
/// 加入码的前缀。加入码是 uuid v4（约 122 位随机），不是 6 位数字：要 ssh 到另一台机器上粘贴，不靠人记。
pub const JOIN_CODE_PREFIX: &str = "ipj_";
/// 加入码多久后失效。
pub const JOIN_TTL_MS: i64 = 10 * 60 * 1000;
/// 转发的请求默认多久没回就算超时（`hub.call_timeout_secs` 可改）。上传附件另给 [`UPLOAD_TIMEOUT_SECS`]。
pub const DEFAULT_CALL_TIMEOUT_SECS: u64 = 30;
/// 转发上传附件的超时。
pub const UPLOAD_TIMEOUT_SECS: u64 = 120;
/// 总控多久 ping 一次节点。
pub const PING_EVERY_SECS: u64 = 15;
/// 这么久没收到节点的任何帧（含 pong）就算离线，断开连接。
pub const OFFLINE_AFTER_SECS: u64 = 45;
/// 总控吊销节点时用的 WebSocket 关闭码。节点收到它（或握手时 401）就不再快速重连。
pub const CLOSE_REVOKED: u16 = 4401;
/// 协议版本不兼容时的关闭码。
pub const CLOSE_INCOMPATIBLE: u16 = 4426;

/// 控制台“节点”页看到的一个节点。
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct NodeInfo {
    /// `local` 是总控自己，其他是 `node_` 开头的 id。
    pub id: String,
    pub name: String,
    /// 人打的标签，如 `region=北京`、`gpu`。
    pub labels: Vec<String>,
    pub state: NodeState,
    /// 是不是总控自己。
    pub is_hub: bool,
    #[ts(type = "number")]
    pub joined_at_ms: i64,
    /// 最后一次连着的时间；正连着时是现在。
    #[ts(type = "number")]
    pub last_seen_ms: i64,
    /// 节点在 `node_hello` 里报的程序版本；没连上过时没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub version: Option<String>,
    /// 节点的主机名；没连上过时没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hostname: Option<String>,
    /// 节点上的员工数（`node_hello` 时报的）；没连上过时没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agents: Option<u32>,
    /// 最近一次的 CPU、内存、磁盘（第 2 步）。只有在线的节点和总控自己有；刚连上、还没报过时没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub status: Option<HostStatus>,
}

/// 节点的状态。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, TS, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NodeState {
    Online,
    Offline,
    /// 最近一次来连时 `/node` 协议版本和总控不同：总控用 [`CLOSE_INCOMPATIBLE`] 关掉连接，不转发请求。
    Incompatible,
}

/// `create_node_invite` 的回复：加入码只在这里出现一次。
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NodeInvite {
    /// `ipj_` 开头的加入码。
    pub code: String,
    /// 加入后节点叫什么。
    pub name: String,
    pub labels: Vec<String>,
    #[ts(type = "number")]
    pub expires_ms: i64,
    /// 在节点主机上运行的命令；总控配了 `hub.public_url` 时才有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command: Option<String>,
}

/// `POST /node/join` 的请求体。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JoinRequest {
    pub code: String,
    /// 节点的主机名，只用来显示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
}

/// `POST /node/join` 成功时的回复。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JoinResponse {
    pub node_id: String,
    /// `ipn_` 开头的节点令牌，只在这里出现一次。
    pub token: String,
    /// 节点在总控上的名字。
    pub name: String,
    /// 总控的名字（`hub.name`）。
    pub hub_name: String,
}

/// `GET /node/check`（带节点令牌）成功时的回复：`ip check` 用它确认令牌还有效、总控连得上。
/// 令牌无效或已吊销时回 401。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeCheck {
    pub node_id: String,
    /// 节点在总控上的名字。
    pub name: String,
    pub hub_name: String,
    /// 总控的 `/node` 协议版本号。
    pub protocol: u32,
}

/// 经总控转来的请求是谁发的。节点按它署名、按它定权限（再和 `node.max_scope` 取低的那个）。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HubCaller {
    /// 设备名；共用令牌（或总控本机不设令牌）连上的控制台为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub scope: Scope,
}

/// 总控 → 节点的帧。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HubFrame {
    /// 回 `node_hello`。`resume_from` 有值时节点从这个序号之后补发事件（总控记得的 epoch 和节点的一样）；
    /// 补不上就发 [`NodeFrame::Lagged`]。没有值时从现在起推。
    Welcome {
        node_id: String,
        name: String,
        hub_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume_from: Option<u64>,
    },
    /// 转发一个请求。节点处理完回 [`NodeFrame::Result`]，`call_id` 原样带回。
    Call {
        call_id: u64,
        caller: HubCaller,
        request: Box<Request>,
    },
}

/// 节点 → 总控的帧（事件帧除外，见模块说明）。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeFrame {
    /// 连上后的第一帧。
    NodeHello {
        protocol: u32,
        version: String,
        /// 节点本次启动的事件 epoch 和最新序号（`events.rs`）。
        epoch: String,
        latest_seq: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hostname: Option<String>,
        agents: u32,
    },
    /// 对一个 `call` 的回复。
    Result {
        call_id: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// 总控要的 `resume_from` 之后的事件节点已经不全了。总控给控制台发 `node_resync`，从现在起接着收。
    Lagged,
    /// 节点的 CPU、内存、磁盘（第 2 步）。`welcome` 后马上发一次，之后每
    /// [`crate::host_status::STATUS_EVERY_SECS`] 秒一次。第 1 步的总控不认这一帧，会忽略（只记一条警告）。
    Status { status: HostStatus },
    /// 节点自己的通知规则挑出来的一条通知（第 3 步）。总控改写标题（前面加节点名）、标签（加节点前缀）、
    /// 打上 `node`，再按各设备的通知设置推给控制台和手机。节点连着总控时自己不发 Web Push。
    Alert { alert: crate::notify::Alert },
    /// 撤掉一个标签的通知（审批在别处处理了、受阻的任务又动了）。总控同样加节点前缀。
    Dismiss { tag: String },
}

/// 节点通知的标签在总控上加的前缀，免得两个节点的 `thread:…` 撞在一起。
pub fn node_tag(node_id: &str, tag: &str) -> String {
    format!("node:{node_id}:{tag}")
}

/// `node: "*"`（第 3 步）：只读的列表请求，总控问自己和所有节点、各自的回复合成一个数组回。
pub const ALL_NODES: &str = "*";

/// 能发给 `node: "*"` 的请求：只读、回复是列表或小对象的那几种。
pub fn fanout_allowed(request: &Request) -> bool {
    matches!(
        request,
        Request::ListAgents
            | Request::ListRoles
            | Request::ListThreads { .. }
            | Request::ListTasks { .. }
            | Request::ListApprovals { .. }
            | Request::ListReports { .. }
            | Request::SpendToday
    )
}

/// `node: "*"` 的回复里一个节点的那份（第 3 步）。总控自己排第一（`local`），之后按节点列表的顺序。
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NodeReply {
    pub node: String,
    pub ok: bool,
    /// 这个节点对原请求的回复，和单发给它时一样。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub data: Option<Value>,
    /// 节点不在线、超时、出错时的原因。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

/// 只在总控自己身上处理、不转发给节点的请求：设备、通知、推送、节点管理都是总控的事。
/// 控制台带着 `node` 发这些请求时，总控忽略 `node`；节点收到转来的这些请求一律拒绝。
pub fn hub_local(request: &Request) -> bool {
    matches!(
        request,
        Request::WhoAmI
            | Request::ListDevices
            | Request::CreatePairing { .. }
            | Request::RenameDevice { .. }
            | Request::SetDeviceScope { .. }
            | Request::RevokeDevice { .. }
            | Request::GetNotifySettings
            | Request::SetNotifySettings { .. }
            | Request::PushKey
            | Request::SubscribePush { .. }
            | Request::UnsubscribePush { .. }
            | Request::Presence { .. }
            | Request::ListNodes
            | Request::CreateNodeInvite { .. }
            | Request::RenameNode { .. }
            | Request::SetNodeLabels { .. }
            | Request::RevokeNode { .. }
    )
}

/// 两档权限里低的那个。
pub fn lower_scope(a: Scope, b: Scope) -> Scope {
    if a == Scope::Daily || b == Scope::Daily {
        Scope::Daily
    } else {
        Scope::Admin
    }
}

/// 节点连总控用的地址：`hub_url` 只接受 https，本机（`localhost`、回环地址）和 `*.ts.net` 也可以用 http
/// （和 App 连主机的规则一样，`docs/ip/apps-plan.md` 4.1）。返回 `/node` 的 WebSocket 地址。
pub fn node_ws_url(hub_url: &str) -> Result<String, String> {
    let base = base_url(hub_url)?;
    let ws = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        unreachable!("base_url 只返回 http(s)")
    };
    Ok(format!("{ws}/node"))
}

/// 检查并规整总控地址：去掉结尾的 `/`，只接受 https，本机和 `*.ts.net` 也可以用 http。
pub fn base_url(hub_url: &str) -> Result<String, String> {
    let url = hub_url.trim().trim_end_matches('/');
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("总控地址 {url} 要以 https:// 开头"))?;
    if rest.is_empty() || rest.contains(['?', '#', '@', ' ']) {
        return Err(format!("总控地址 {url} 不对：只写 https://主机[:端口][/路径]"));
    }
    let host_port = rest.split('/').next().unwrap_or_default();
    let host = if let Some(v6) = host_port.strip_prefix('[') {
        v6.split(']').next().unwrap_or_default()
    } else {
        host_port.rsplit_once(':').map_or(host_port, |(h, _)| h)
    }
    .to_ascii_lowercase();
    match scheme {
        "https" => Ok(url.to_string()),
        "http" if host == "localhost" || host.ends_with(".ts.net") || is_loopback(&host) => Ok(url.to_string()),
        "http" => Err(format!(
            "总控地址 {url} 用的是明文 http，节点令牌会被明文传输。请用 https（本机和 Tailscale 的 *.ts.net 除外）"
        )),
        _ => Err(format!("总控地址 {url} 要以 https:// 开头")),
    }
}

fn is_loopback(host: &str) -> bool {
    host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_urls_must_be_https_except_local_and_tailscale() {
        assert_eq!(
            node_ws_url("https://hub.example.com/").unwrap(),
            "wss://hub.example.com/node"
        );
        assert_eq!(
            node_ws_url("https://hub.example.com/ip").unwrap(),
            "wss://hub.example.com/ip/node"
        );
        assert_eq!(
            node_ws_url("http://127.0.0.1:7878").unwrap(),
            "ws://127.0.0.1:7878/node"
        );
        assert_eq!(node_ws_url("http://[::1]:7878").unwrap(), "ws://[::1]:7878/node");
        assert_eq!(
            node_ws_url("http://localhost:7878").unwrap(),
            "ws://localhost:7878/node"
        );
        assert_eq!(
            node_ws_url("http://hub.tail1234.ts.net").unwrap(),
            "ws://hub.tail1234.ts.net/node"
        );
        assert!(node_ws_url("http://hub.example.com").is_err());
        assert!(node_ws_url("http://10.0.0.2:7878").is_err());
        assert!(node_ws_url("ftp://hub.example.com").is_err());
        assert!(node_ws_url("hub.example.com").is_err());
        assert!(node_ws_url("https://user@hub.example.com").is_err());
    }

    #[test]
    fn device_and_node_management_stay_on_the_hub() {
        assert!(hub_local(&Request::ListNodes));
        assert!(hub_local(&Request::Presence { active: true }));
        assert!(!hub_local(&Request::ListAgents));
        assert_eq!(lower_scope(Scope::Admin, Scope::Daily), Scope::Daily);
        assert_eq!(lower_scope(Scope::Admin, Scope::Admin), Scope::Admin);
    }

    #[test]
    fn call_frames_round_trip() {
        let frame = HubFrame::Call {
            call_id: 7,
            caller: HubCaller {
                name: Some("张三的手机".into()),
                scope: Scope::Daily,
            },
            request: Box::new(Request::ListAgents),
        };
        let text = serde_json::to_string(&frame).unwrap();
        assert_eq!(
            text,
            r#"{"type":"call","call_id":7,"caller":{"name":"张三的手机","scope":"daily"},"request":{"type":"list_agents"}}"#
        );
        let back: HubFrame = serde_json::from_str(&text).unwrap();
        assert!(matches!(back, HubFrame::Call { call_id: 7, .. }));
    }
}
