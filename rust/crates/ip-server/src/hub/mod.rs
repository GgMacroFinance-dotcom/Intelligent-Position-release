//! 总控（`docs/ip/multi-node.md`，`docs/ip/m2-spec.md` D-68）：节点表、加入码、节点令牌、`/node` 连接、
//! 把控制台的请求转给节点、把节点的事件合进总控自己的事件流。
//!
//! 接口骨架，实现见各函数的说明（多节点第 1 步）。

use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use ip_store::Store;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::App;
use crate::config::HubConfig;
use crate::node_wire::{HubCaller, JoinRequest, NodeInfo, NodeInvite};
use crate::protocol::{Request, ServerFrame};

/// 总控的共享状态，挂在 [`App`] 上（`app.hub`）。
pub struct Hub {
    name: String,
    public_url: Option<String>,
    call_timeout_secs: u64,
    #[allow(dead_code)]
    store: Store,
    frames: broadcast::Sender<ServerFrame>,
}

impl Hub {
    pub fn new(store: Store, config: &HubConfig) -> Self {
        Self {
            name: config.name.trim().to_string(),
            public_url: config.public_url.clone(),
            call_timeout_secs: config
                .call_timeout_secs
                .unwrap_or(crate::node_wire::DEFAULT_CALL_TIMEOUT_SECS),
            store,
            frames: broadcast::channel(64).0,
        }
    }

    /// 启动时从库里读节点表。
    pub async fn load(&self) -> Result<(), String> {
        Ok(())
    }

    /// 总控的名字（`hub.name`）。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 总控对外的地址（`hub.public_url`）。
    pub fn public_url(&self) -> Option<&str> {
        self.public_url.as_deref()
    }

    /// 转发请求的超时。
    pub fn call_timeout_secs(&self) -> u64 {
        self.call_timeout_secs
    }

    /// 节点状态变化的帧（`node_changed`、`node_resync`），`/ws` 的各连接收听。
    pub fn subscribe(&self) -> broadcast::Receiver<ServerFrame> {
        self.frames.subscribe()
    }

    /// 节点列表：总控自己（`local`，`local_agents` 是它的员工数）排第一，其余按加入时间。
    pub async fn list(&self, _local_agents: usize) -> Result<Vec<NodeInfo>, String> {
        Err("多节点第 1 步：未实现".into())
    }

    /// 生成一个加入码。
    pub async fn invite(&self, _name: &str, _labels: Vec<String>, _now_ms: i64) -> Result<NodeInvite, String> {
        Err("多节点第 1 步：未实现".into())
    }

    pub async fn rename(&self, _id: &str, _name: &str, _local_agents: usize) -> Result<Vec<NodeInfo>, String> {
        Err("多节点第 1 步：未实现".into())
    }

    pub async fn set_labels(
        &self,
        _id: &str,
        _labels: Vec<String>,
        _local_agents: usize,
    ) -> Result<Vec<NodeInfo>, String> {
        Err("多节点第 1 步：未实现".into())
    }

    /// 吊销：删掉节点和令牌哈希，断开它的连接（关闭码 `CLOSE_REVOKED`）。
    pub async fn revoke(&self, _id: &str, _local_agents: usize) -> Result<Vec<NodeInfo>, String> {
        Err("多节点第 1 步：未实现".into())
    }

    /// 把一个请求转给节点，等它回。节点不在线时立即回错，不排队；超时回错。
    pub async fn call(&self, node_id: &str, _caller: HubCaller, _request: Request) -> Result<Value, String> {
        Err(format!("节点 {node_id} 不在线"))
    }
}

/// `POST /node/join`：用加入码换节点令牌。
pub async fn join(
    State(_app): State<App>,
    _headers: HeaderMap,
    axum::Json(_body): axum::Json<JoinRequest>,
) -> Response {
    (StatusCode::NOT_IMPLEMENTED, "多节点第 1 步：未实现").into_response()
}

/// `GET /node`：节点带着节点令牌连上来（WebSocket）。
pub async fn node_socket(State(_app): State<App>, _headers: HeaderMap, _upgrade: WebSocketUpgrade) -> Response {
    (StatusCode::NOT_IMPLEMENTED, "多节点第 1 步：未实现").into_response()
}

/// `GET /node/check`：节点带着节点令牌问一下自己还在不在（`ip check` 用），回 [`crate::node_wire::NodeCheck`]，
/// 令牌无效时 401。不算一次连接，不影响正连着的 `/node`。
pub async fn check(State(_app): State<App>, _headers: HeaderMap) -> Response {
    (StatusCode::NOT_IMPLEMENTED, "多节点第 1 步：未实现").into_response()
}

/// 不经过运行中的服务生成加入码（`ip node invite` 用），存进库里，运行中的总控换令牌时读得到。
pub async fn create_invite(
    _store: &Store,
    _name: &str,
    _labels: Vec<String>,
    _public_url: Option<&str>,
    _now_ms: i64,
) -> Result<NodeInvite, String> {
    Err("多节点第 1 步：未实现".into())
}

/// 不经过运行中的服务读节点表（`ip node list` 用）。在线状态读不到，一律按离线给。
pub async fn list_stored(_store: &Store) -> Result<Vec<NodeInfo>, String> {
    Err("多节点第 1 步：未实现".into())
}
