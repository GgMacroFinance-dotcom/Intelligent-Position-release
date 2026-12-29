//! 总控（`docs/ip/multi-node.md`，`docs/ip/m2-spec.md` D-68）：节点表、加入码、节点令牌、`/node` 连接、
//! 把控制台的请求转给节点、把节点的事件合进总控自己的事件流。
//!
//! - 节点表和加入码见 [`registry`]：存在设置表里，只存令牌和加入码的 SHA-256，和设备配对一样。
//! - 节点的 `/node` 连接见 [`session`]：先等 `node_hello`，回 `welcome`，之后收事件和回复、发转发的请求。
//! - 总控只转发，不存节点上的员工、对话、任务和记忆。

mod registry;
mod session;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use ip_store::Store;
use serde_json::Value;
use tokio::sync::{broadcast, oneshot};

use crate::App;
use crate::config::HubConfig;
use crate::host_status::{HostStatus, STATUS_EVERY_SECS, Sampler};
use crate::node_wire::{
    CLOSE_REVOKED, HubCaller, HubFrame, JOIN_TTL_MS, JoinRequest, JoinResponse, LOCAL_NODE, NODE_PROTOCOL, NodeCheck,
    NodeInfo, NodeInvite, NodeState, UPLOAD_TIMEOUT_SECS,
};
use crate::protocol::{Request, ServerFrame};

pub use registry::JoinError;
use registry::{MAX_FAILED_JOINS, NodeRecord};
use session::Conn;

/// 节点断开多少秒还没连回来才发“离线”通知（第 3 步）。
const OFFLINE_ALERT_AFTER_SECS: u64 = 60;

/// 节点在 `/node` 上一条消息最大多少字节：要装得下转发的附件（base64 后约大三分之一）再加信封，
/// 留足余量。
const MAX_MESSAGE_BYTES: usize = 16 << 20;
const _: () = assert!(MAX_MESSAGE_BYTES > crate::attachments::MAX_BYTES.div_ceil(3) * 4 + (1 << 20));

/// 节点上次连着时，总控收到它哪次启动（epoch）的第几个事件。重连时 epoch 一样就从这里接着补。
struct Resume {
    epoch: String,
    last_seq: u64,
}

/// 每个节点最多有一个离线计时器或一条待撤销的离线通知。
enum OfflineAlert {
    Waiting(tokio::task::AbortHandle),
    Sent(Weak<crate::notify::Notifier>),
}

/// 总控的共享状态，挂在 [`App`] 上（`app.hub`）。
pub struct Hub {
    name: String,
    public_url: Option<String>,
    call_timeout_secs: u64,
    store: Store,
    frames: broadcast::Sender<ServerFrame>,
    /// 总控这次启动的时间，节点列表里 `local` 的加入时间。
    started_ms: i64,
    /// 总控自己的主机名，[`Hub::load`] 时读。
    hostname: OnceLock<Option<String>>,
    /// 串行化节点表和加入码的读改写。
    write: tokio::sync::Mutex<()>,
    /// 最近猜错加入码的时间。
    failures: Mutex<VecDeque<i64>>,
    /// 节点 id → 正连着的 `/node` 连接。
    live: Mutex<HashMap<String, Arc<Conn>>>,
    /// 节点 id → 它最近一次报的 `/node` 协议版本（和总控不同）。总控用 `CLOSE_INCOMPATIBLE` 关掉这样的连接，
    /// 节点过一阵再试；这期间节点页显示“版本不兼容”，转给它的请求立即回错。协议对得上的节点连上来时去掉。
    incompatible: Mutex<HashMap<String, u32>>,
    /// 节点 id → 上次收到的事件到哪儿了。只在内存里，总控重启后节点一律从现在起推。
    resume: Mutex<HashMap<String, Resume>>,
    next_call: AtomicU64,
    next_conn: AtomicU64,
    /// 总控自己最近一次的 CPU、内存、磁盘（第 2 步，[`spawn_local_status`]）。
    local_status: Mutex<Option<HostStatus>>,
    /// 节点断开多久还没回来才发“离线”通知（第 3 步）。测试里调短。
    offline_alert_after: Mutex<Duration>,
    offline_alerts: Mutex<HashMap<String, OfflineAlert>>,
}

impl Hub {
    pub fn new(store: Store, config: &HubConfig) -> Self {
        Self {
            name: config.name.trim().to_string(),
            public_url: config.public_url.clone(),
            call_timeout_secs: config
                .call_timeout_secs
                .unwrap_or(crate::node_wire::DEFAULT_CALL_TIMEOUT_SECS)
                .max(1),
            store,
            frames: broadcast::channel(64).0,
            started_ms: ip_core::now_ms(),
            hostname: OnceLock::new(),
            write: tokio::sync::Mutex::new(()),
            failures: Mutex::new(VecDeque::new()),
            live: Mutex::new(HashMap::new()),
            incompatible: Mutex::new(HashMap::new()),
            resume: Mutex::new(HashMap::new()),
            next_call: AtomicU64::new(1),
            next_conn: AtomicU64::new(1),
            local_status: Mutex::new(None),
            offline_alert_after: Mutex::new(Duration::from_secs(OFFLINE_ALERT_AFTER_SECS)),
            offline_alerts: Mutex::new(HashMap::new()),
        }
    }

    /// 启动时读一遍节点表（格式不对就不启动），顺便读本机主机名。节点表本身每次都从库里读，
    /// 这样 `ip node invite` 等另一个进程写进库的东西运行中的总控也看得到。
    pub async fn load(&self) -> Result<(), String> {
        let nodes = registry::records(&self.store).await?;
        let hostname = tokio::fs::read_to_string("/proc/sys/kernel/hostname")
            .await
            .ok()
            .and_then(|h| registry::clean_reported(&h));
        let _ = self.hostname.set(hostname);
        tracing::info!(hub = %self.name, nodes = nodes.len(), "总控已打开");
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
    pub async fn list(&self, local_agents: usize) -> Result<Vec<NodeInfo>, String> {
        let now = ip_core::now_ms();
        let mut records = registry::records(&self.store).await?;
        records.sort_by(|a, b| a.joined_at_ms.cmp(&b.joined_at_ms).then_with(|| a.id.cmp(&b.id)));
        let mut out = Vec::with_capacity(records.len() + 1);
        out.push(NodeInfo {
            id: LOCAL_NODE.into(),
            name: self.name.clone(),
            labels: Vec::new(),
            state: NodeState::Online,
            is_hub: true,
            joined_at_ms: self.started_ms,
            last_seen_ms: now,
            version: Some(env!("CARGO_PKG_VERSION").into()),
            hostname: self.hostname.get().cloned().flatten(),
            agents: Some(u32::try_from(local_agents).unwrap_or(u32::MAX)),
            status: lock(&self.local_status).clone(),
        });
        out.extend(records.iter().map(|r| {
            let mut info = r.info(self.state(&r.id), now);
            info.status = self.conn(&r.id).and_then(|c| c.status());
            info
        }));
        Ok(out)
    }

    /// 生成一个加入码。
    pub async fn invite(&self, name: &str, labels: Vec<String>, now_ms: i64) -> Result<NodeInvite, String> {
        let _w = self.write.lock().await;
        let invite = registry::create_invite(&self.store, name, labels, self.public_url(), now_ms).await?;
        tracing::info!(name = %invite.name, "生成了节点加入码");
        Ok(invite)
    }

    pub async fn rename(&self, id: &str, name: &str, local_agents: usize) -> Result<Vec<NodeInfo>, String> {
        let name = registry::clean_name(name)?;
        let record = self
            .update(id, |r| r.name.clone_from(&name))
            .await?
            .ok_or_else(|| format!("没有节点 {id}"))?;
        if let Some(conn) = self.conn(id) {
            conn.set_name(&record.name);
        }
        self.changed(&record, false);
        self.list(local_agents).await
    }

    pub async fn set_labels(
        &self,
        id: &str,
        labels: Vec<String>,
        local_agents: usize,
    ) -> Result<Vec<NodeInfo>, String> {
        let labels = registry::clean_labels(labels)?;
        let record = self
            .update(id, |r| r.labels.clone_from(&labels))
            .await?
            .ok_or_else(|| format!("没有节点 {id}"))?;
        self.changed(&record, false);
        self.list(local_agents).await
    }

    /// 吊销：删掉节点和令牌哈希，断开它的连接（关闭码 `CLOSE_REVOKED`）。
    pub async fn revoke(&self, id: &str, local_agents: usize) -> Result<Vec<NodeInfo>, String> {
        let record = {
            let _w = self.write.lock().await;
            let records = registry::records(&self.store).await?;
            let Some(record) = records.iter().find(|r| r.id == id).cloned() else {
                return Err(format!("没有节点 {id}"));
            };
            let rest: Vec<NodeRecord> = records.into_iter().filter(|r| r.id != id).collect();
            registry::put(&self.store, registry::NODES_KEY, &rest).await?;
            record
        };
        lock(&self.resume).remove(id);
        lock(&self.incompatible).remove(id);
        let conn = lock(&self.live).remove(id);
        if let Some(conn) = conn {
            conn.fail_all(&format!("节点 {} 已吊销", record.name));
            conn.close(CLOSE_REVOKED);
        }
        self.clear_offline_alert(id);
        self.changed(&record, true);
        tracing::info!(node = %record.id, name = %record.name, "节点已吊销");
        self.list(local_agents).await
    }

    /// 把一个请求转给节点，等它回。节点不在线时立即回错，不排队；超时回错。
    pub async fn call(&self, node_id: &str, caller: HubCaller, request: Request) -> Result<Value, String> {
        let Some(conn) = self.conn(node_id) else {
            let incompatible = lock(&self.incompatible).contains_key(node_id);
            return Err(match self.record(node_id).await {
                Ok(Some(r)) if incompatible => format!("节点 {} 的版本和总控不兼容，先升级", r.name),
                Ok(Some(r)) => format!("节点 {} 不在线", r.name),
                Ok(None) => format!("没有节点 {node_id}"),
                Err(e) => format!("读节点表失败：{e}"),
            });
        };
        let name = conn.name();
        let secs = if matches!(request, Request::UploadAttachment { .. }) {
            UPLOAD_TIMEOUT_SECS
        } else {
            self.call_timeout_secs
        };
        let call_id = self.next_call.fetch_add(1, Ordering::Relaxed);
        let text = serde_json::to_string(&HubFrame::Call {
            call_id,
            caller,
            request: Box::new(request),
        })
        .map_err(|e| e.to_string())?;
        let (tx, rx) = oneshot::channel();
        // 守卫丢掉时（回了、超时、调用方不等了）从待回的表里删掉这一项。
        let pending = conn.expect(call_id, tx);
        let wait = async {
            conn.send(text).await.map_err(|()| format!("节点 {name} 断开了"))?;
            rx.await.unwrap_or_else(|_| Err(format!("节点 {name} 断开了")))
        };
        let result = match tokio::time::timeout(Duration::from_secs(secs), wait).await {
            Ok(result) => result,
            Err(_) => Err(format!("节点 {name} {secs} 秒没回")),
        };
        drop(pending);
        result
    }

    /// 用加入码换节点令牌。
    pub async fn claim(&self, code: &str, hostname: Option<&str>, now_ms: i64) -> Result<JoinResponse, JoinError> {
        let store = &self.store;
        let _w = self.write.lock().await;
        if self.recent_failures(now_ms) >= MAX_FAILED_JOINS {
            return Err(JoinError::TooManyAttempts);
        }
        let code = code.trim();
        let invites = registry::live_invites(store, now_ms).await.map_err(JoinError::Store)?;
        let records = registry::records(store).await.map_err(JoinError::Store)?;
        let Some(invite) = registry::find_invite(&invites, &records, code).cloned() else {
            let failures = self.fail(now_ms);
            if failures >= MAX_FAILED_JOINS {
                tracing::warn!("节点加入码猜错 {failures} 次，作废所有待用的加入码");
                registry::put(store, registry::INVITES_KEY, &Vec::<registry::Invite>::new())
                    .await
                    .map_err(JoinError::Store)?;
                return Err(JoinError::TooManyAttempts);
            }
            return Err(JoinError::Invalid);
        };
        let (record, token) = registry::new_record(&invite, hostname, now_ms);
        let mut next = records;
        next.push(record.clone());
        registry::put(store, registry::NODES_KEY, &next)
            .await
            .map_err(JoinError::Store)?;
        let rest: Vec<registry::Invite> = invites.into_iter().filter(|i| i.id != invite.id).collect();
        // 删不掉也不要紧：节点表里记着用过的加入码，不会被换第二次。
        let _ = registry::put(store, registry::INVITES_KEY, &rest).await;
        tracing::info!(node = %record.id, name = %record.name, "新节点加入");
        self.changed(&record, false);
        Ok(JoinResponse {
            node_id: record.id,
            token,
            name: record.name,
            hub_name: self.name.clone(),
        })
    }

    /// 这个节点令牌是哪个节点的。每次从库里读：节点连上来的次数很少。
    async fn authenticate(&self, token: &str) -> Result<Option<NodeRecord>, String> {
        let Some(hash) = registry::token_hash(token) else {
            return Ok(None);
        };
        let records = registry::records(&self.store).await?;
        Ok(records.into_iter().find(|r| r.token_sha256 == hash))
    }

    async fn record(&self, id: &str) -> Result<Option<NodeRecord>, String> {
        Ok(registry::records(&self.store).await?.into_iter().find(|r| r.id == id))
    }

    /// 改一个节点的记录；没有这个节点时返回 `None`。
    async fn update(&self, id: &str, change: impl FnOnce(&mut NodeRecord)) -> Result<Option<NodeRecord>, String> {
        let _w = self.write.lock().await;
        let mut records = registry::records(&self.store).await?;
        let Some(record) = records.iter_mut().find(|r| r.id == id) else {
            return Ok(None);
        };
        change(record);
        let record = record.clone();
        registry::put(&self.store, registry::NODES_KEY, &records).await?;
        Ok(Some(record))
    }

    fn conn(&self, id: &str) -> Option<Arc<Conn>> {
        lock(&self.live).get(id).cloned()
    }

    fn state(&self, id: &str) -> NodeState {
        if self.conn(id).is_some() {
            NodeState::Online
        } else if lock(&self.incompatible).contains_key(id) {
            NodeState::Incompatible
        } else {
            NodeState::Offline
        }
    }

    /// 告诉各控制台这个节点变了（或删了）。
    fn changed(&self, record: &NodeRecord, removed: bool) {
        let state = if removed {
            NodeState::Offline
        } else {
            self.state(&record.id)
        };
        let node = record.info(state, ip_core::now_ms());
        // 没有控制台连着时发送失败，不要紧。
        let _ = self.frames.send(ServerFrame::NodeChanged { node, removed });
    }

    /// 节点断开后等一阵（[`OFFLINE_ALERT_AFTER_SECS`]）：还没连回来、也没被吊销，就发一条“离线”通知
    /// （要人处理那一档）。网络抖一下马上连回来的不发。
    fn watch_offline(self: &Arc<Self>, notifier: &Arc<crate::notify::Notifier>, id: &str) {
        let mut alerts = lock(&self.offline_alerts);
        // 重连在 welcome 前就失败，不能重复发已经弹出的提醒。
        if matches!(alerts.get(id), Some(OfflineAlert::Sent(_))) {
            return;
        }
        let hub = Arc::downgrade(self);
        let notifier = Arc::downgrade(notifier);
        let node_id = id.to_owned();
        let wait = *lock(&self.offline_alert_after);
        let timer = tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let (Some(hub), Some(notifier)) = (hub.upgrade(), notifier.upgrade()) else {
                return;
            };
            // 等待中可能改了名字。查库期间也可能重连、再次断开或被吊销。
            let record = hub.record(&node_id).await;
            // 和断线登记保持同一个锁顺序。校验、标为已发和广播之间不能插入撤销。
            let live = lock(&hub.live);
            let mut alerts = lock(&hub.offline_alerts);
            if !matches!(alerts.get(&node_id), Some(OfflineAlert::Waiting(t)) if t.id() == tokio::task::id()) {
                return;
            }
            alerts.remove(&node_id);
            let Ok(Some(record)) = record else { return };
            if live.contains_key(&node_id) {
                return;
            }
            let name = record.name;
            alerts.insert(node_id.clone(), OfflineAlert::Sent(Arc::downgrade(&notifier)));
            tracing::warn!(node = %node_id, name = %name, "节点 {} 秒没连回来，发离线通知", wait.as_secs());
            notifier.alert(crate::notify::Alert {
                kind: crate::notify::AlertKind::NodeOffline,
                level: crate::notify::AlertLevel::NeedsMe,
                title: format!("节点「{name}」离线了"),
                body: format!(
                    "已经 {} 秒连不上总控。那台主机上的员工和定时任务照常在跑，只是这里看不到、也发不了消息；去“节点”页看最后在线时间。",
                    wait.as_secs()
                ),
                tag: crate::node_wire::node_tag(&node_id, "offline"),
                thread_id: None,
                role_id: None,
                at_ms: ip_core::now_ms(),
                node: None,
            });
        });
        if let Some(OfflineAlert::Waiting(old)) =
            alerts.insert(id.to_owned(), OfflineAlert::Waiting(timer.abort_handle()))
        {
            old.abort();
        }
    }

    /// 重连或吊销时，取消这一段离线的计时，已经发出的通知按原标签撤掉。
    fn clear_offline_alert(&self, id: &str) {
        let mut alerts = lock(&self.offline_alerts);
        match alerts.remove(id) {
            Some(OfflineAlert::Waiting(timer)) => timer.abort(),
            Some(OfflineAlert::Sent(notifier)) => {
                if let Some(notifier) = notifier.upgrade() {
                    notifier.send(crate::notify::Outgoing::Dismiss(crate::node_wire::node_tag(
                        id, "offline",
                    )));
                }
            }
            None => {}
        }
    }

    /// 测试用：离线通知等多久。
    #[cfg(test)]
    pub(crate) fn set_offline_alert_after(&self, wait: Duration) {
        *lock(&self.offline_alert_after) = wait;
    }

    /// 记下一个节点（`local` 是总控自己）最近的状态，推给各控制台。
    fn status(&self, id: &str, status: HostStatus) {
        let _ = self.frames.send(ServerFrame::NodeStatus {
            node: id.to_string(),
            status,
        });
    }

    /// 总控自己取了一次样。
    pub fn set_local_status(&self, status: HostStatus) {
        *lock(&self.local_status) = Some(status.clone());
        self.status(LOCAL_NODE, status);
    }

    fn resync(&self, id: &str) {
        let _ = self.frames.send(ServerFrame::NodeResync { node: id.to_string() });
    }

    /// 节点这次连上来从哪里接着收：epoch 和上次一样就从上次收到的序号接着补，否则从节点现在的序号起推。
    fn resume_from(&self, id: &str, epoch: &str, latest_seq: u64) -> Option<u64> {
        let mut resume = lock(&self.resume);
        match resume.get(id) {
            Some(r) if r.epoch == epoch && r.last_seq <= latest_seq => Some(r.last_seq),
            _ => {
                resume.insert(
                    id.to_string(),
                    Resume {
                        epoch: epoch.to_string(),
                        last_seq: latest_seq,
                    },
                );
                None
            }
        }
    }

    fn received(&self, id: &str, epoch: &str, seq: u64) {
        if let Some(r) = lock(&self.resume).get_mut(id)
            && r.epoch == epoch
        {
            r.last_seq = seq;
        }
    }

    fn fail(&self, now_ms: i64) -> usize {
        let mut failures = lock(&self.failures);
        failures.push_back(now_ms);
        while failures.front().is_some_and(|t| now_ms - t > JOIN_TTL_MS) {
            failures.pop_front();
        }
        failures.len()
    }

    fn recent_failures(&self, now_ms: i64) -> usize {
        lock(&self.failures)
            .iter()
            .filter(|t| now_ms - **t <= JOIN_TTL_MS)
            .count()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 节点从不带 `Origin`；带了就是浏览器（别的网页借浏览器发来的），一律拒绝。
fn from_browser(headers: &HeaderMap) -> Option<Response> {
    headers.contains_key(header::ORIGIN).then(|| {
        tracing::warn!(origin = ?headers.get(header::ORIGIN), "拒绝带 Origin 的节点请求");
        error(StatusCode::FORBIDDEN, "节点入口不接受浏览器发来的请求")
    })
}

fn bearer(headers: &HeaderMap) -> &str {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("")
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, axum::Json(serde_json::json!({ "error": message.into() }))).into_response()
}

fn no_hub() -> Response {
    error(StatusCode::NOT_FOUND, "这台主机没有打开总控")
}

/// 按节点令牌找节点：找到返回记录，否则返回该回的错误（装箱，`Response` 太大）。
async fn authorized(hub: &Hub, headers: &HeaderMap) -> Result<NodeRecord, Box<Response>> {
    match hub.authenticate(bearer(headers)).await {
        Ok(Some(record)) => Ok(record),
        Ok(None) => Err(Box::new(error(StatusCode::UNAUTHORIZED, "节点令牌无效或已吊销"))),
        Err(e) => {
            tracing::warn!("读节点表失败：{e}");
            Err(Box::new(error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读节点表失败：{e}"),
            )))
        }
    }
}

/// `POST /node/join`：用加入码换节点令牌。
pub async fn join(State(app): State<App>, headers: HeaderMap, axum::Json(body): axum::Json<JoinRequest>) -> Response {
    let Some(hub) = &app.hub else { return no_hub() };
    if let Some(denied) = from_browser(&headers) {
        return denied;
    }
    match hub.claim(&body.code, body.hostname.as_deref(), ip_core::now_ms()).await {
        Ok(joined) => axum::Json(joined).into_response(),
        Err(e) => {
            let status = match e {
                JoinError::Invalid => StatusCode::BAD_REQUEST,
                JoinError::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
                JoinError::Store(_) => StatusCode::INTERNAL_SERVER_ERROR,
            };
            error(status, e.to_string())
        }
    }
}

/// `GET /node`：节点带着节点令牌连上来（WebSocket）。
pub async fn node_socket(State(app): State<App>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    let Some(hub) = app.hub.clone() else { return no_hub() };
    if let Some(denied) = from_browser(&headers) {
        return denied;
    }
    let record = match authorized(&hub, &headers).await {
        Ok(record) => record,
        Err(denied) => return *denied,
    };
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| session::run(app, hub, record, socket))
}

/// `GET /node/check`：节点带着节点令牌问一下自己还在不在（`ip check` 用），回 [`crate::node_wire::NodeCheck`]，
/// 令牌无效时 401。不算一次连接，不影响正连着的 `/node`。
pub async fn check(State(app): State<App>, headers: HeaderMap) -> Response {
    let Some(hub) = &app.hub else { return no_hub() };
    if let Some(denied) = from_browser(&headers) {
        return denied;
    }
    match authorized(hub, &headers).await {
        Ok(record) => axum::Json(NodeCheck {
            node_id: record.id,
            name: record.name,
            hub_name: hub.name.clone(),
            protocol: NODE_PROTOCOL,
        })
        .into_response(),
        Err(denied) => *denied,
    }
}

/// 不经过运行中的服务生成加入码（`ip node invite` 用），存进库里，运行中的总控换令牌时读得到。
pub async fn create_invite(
    store: &Store,
    name: &str,
    labels: Vec<String>,
    public_url: Option<&str>,
    now_ms: i64,
) -> Result<NodeInvite, String> {
    registry::create_invite(store, name, labels, public_url, now_ms).await
}

/// 每 [`STATUS_EVERY_SECS`] 秒取一次总控自己的状态（第 2 步）。`closing` 变成 true 时停下。
pub fn spawn_local_status(
    hub: Arc<Hub>,
    disk_path: std::path::PathBuf,
    mut closing: tokio::sync::watch::Receiver<bool>,
) {
    tokio::spawn(async move {
        let mut sampler = Sampler::new(disk_path);
        let mut tick = tokio::time::interval(Duration::from_secs(STATUS_EVERY_SECS));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = closing.wait_for(|c| *c) => return,
                _ = tick.tick() => hub.set_local_status(sampler.sample(ip_core::now_ms())),
            }
        }
    });
}

/// 不经过运行中的服务读节点表（`ip node list` 用）。在线状态读不到，一律按离线给。
pub async fn list_stored(store: &Store) -> Result<Vec<NodeInfo>, String> {
    let mut records = registry::records(store).await?;
    records.sort_by(|a, b| a.joined_at_ms.cmp(&b.joined_at_ms).then_with(|| a.id.cmp(&b.id)));
    Ok(records.iter().map(|r| r.info(NodeState::Offline, 0)).collect())
}
