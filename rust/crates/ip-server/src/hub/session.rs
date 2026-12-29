//! 一个节点的 `/node` 连接（D-68）。
//!
//! 1. 节点连上后 10 秒内要发 `node_hello`，否则断开。协议版本不同时用 `CLOSE_INCOMPATIBLE` 关掉连接
//!    （关闭原因里写明升级哪一边），节点页显示“版本不兼容”，转给它的请求立即回错，直到协议对得上的连接上来。
//! 2. 总控回 `welcome`。总控记得这个节点上次那次启动（epoch）的事件收到了第几个，epoch 一样就让节点从那里接着补；
//!    不一样就从现在起推，并让控制台重新拉这个节点的列表（`node_resync`）。
//! 3. 之后收节点的事件（换成总控的序号、加上 `node` 推给控制台）和对转发请求的回复；转发的请求经 mpsc 交给这里发出。
//! 4. 节点每 15 秒报一次 CPU、内存、磁盘（`status` 帧，第 2 步）：记在连接上，推 `node_status` 给控制台。
//! 5. 节点的通知（`alert`、`dismiss` 帧，第 3 步）：限速，标签加节点前缀，标题前面加节点名，交给总控的通知。
//! 6. 每 `PING_EVERY_SECS` 秒 ping 一次，`OFFLINE_AFTER_SECS` 秒没收到任何帧就断开。断开时所有等着回复的请求都回错。

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message as WsMessage, Utf8Bytes, WebSocket};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot, watch};

use super::registry::{NodeRecord, clean_reported};
use super::{Hub, lock};
use crate::App;
use crate::host_status::HostStatus;
use crate::node_wire::{
    CLOSE_INCOMPATIBLE, CLOSE_REVOKED, HubFrame, NODE_PROTOCOL, NodeFrame, OFFLINE_AFTER_SECS, PING_EVERY_SECS,
    node_tag,
};
use crate::notify::Outgoing;

/// 连上后多久内要发 `node_hello`。
const HELLO_WITHIN: Duration = Duration::from_secs(10);
/// 每个节点每秒最多推多少个事件（平均），以及一下子最多推多少个。超了就断开：节点那边多半出了毛病。
const EVENTS_PER_SEC: f64 = 1000.0;
const EVENT_BURST: f64 = 5000.0;
/// 同一类“看不懂的帧”多久最多记一次警告。
const WARN_EVERY: Duration = Duration::from_secs(60);
/// 节点发来的通知每秒最多几条（平均）、一下子最多几条。
const ALERTS_PER_SEC: f64 = 1.0;
const ALERT_BURST: f64 = 30.0;
/// 节点通知的标题、正文、标签最多多少字（按字符算），超了截断。
const MAX_ALERT_TITLE: usize = 120;
const MAX_ALERT_BODY: usize = 400;
const MAX_ALERT_TAG: usize = 200;

/// 最多留 `max` 个字符。
fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((i, _)) => text[..i].to_string(),
        None => text.to_string(),
    }
}

/// 节点报状态最密多久一次，再密的丢掉（节点自己 15 秒报一次）。
const MIN_STATUS_GAP: Duration = Duration::from_secs(1);
/// 发给节点的请求最多积压几个。
const OUTBOX: usize = 256;
/// 关闭码：同一个节点又连上来一个连接，旧的让位。
const CLOSE_REPLACED: u16 = 4409;
/// 关闭码：节点违反约定（没先发 `node_hello`、事件太多）。
const CLOSE_POLICY: u16 = 1008;
/// 关闭码：总控在关。
const CLOSE_GOING_AWAY: u16 = 1001;

type Reply = Result<Value, String>;

/// 一个正连着的节点。总控转发请求时用它。
pub(super) struct Conn {
    /// 本进程内唯一，分辨“还是不是我这个连接”。
    id: u64,
    /// 节点现在的名字（连着时可能被改名）。
    name: Mutex<String>,
    out: mpsc::Sender<String>,
    /// call_id → 等回复的人。只认总控发给这个连接、还没回过的 call_id。
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    close: watch::Sender<Option<u16>>,
    /// 节点最近一次报的状态和收到的时间（第 2 步）。
    status: Mutex<Option<(HostStatus, Instant)>>,
}

impl Conn {
    pub fn name(&self) -> String {
        lock(&self.name).clone()
    }

    /// 节点最近一次报的 CPU、内存、磁盘。
    pub fn status(&self) -> Option<HostStatus> {
        lock(&self.status).as_ref().map(|(s, _)| s.clone())
    }

    pub fn set_name(&self, name: &str) {
        name.clone_into(&mut lock(&self.name));
    }

    /// 记下一个等回复的请求；返回的守卫丢掉时删掉这一项。
    pub fn expect(&self, call_id: u64, reply: oneshot::Sender<Reply>) -> Pending<'_> {
        lock(&self.pending).insert(call_id, reply);
        Pending { conn: self, call_id }
    }

    /// 交给连接发出去。连接已经断了时返回错。
    pub async fn send(&self, text: String) -> Result<(), ()> {
        self.out.send(text).await.map_err(|_| ())
    }

    /// 所有等着回复的请求都回这个错。
    pub fn fail_all(&self, error: &str) {
        let pending: Vec<_> = lock(&self.pending).drain().collect();
        for (_, reply) in pending {
            let _ = reply.send(Err(error.to_string()));
        }
    }

    /// 让连接用这个关闭码断开。
    pub fn close(&self, code: u16) {
        self.close.send_replace(Some(code));
    }

    /// 节点回了一个请求。不是发给它的、或者已经回过的 call_id 返回 false。
    fn complete(&self, call_id: u64, reply: Reply) -> bool {
        match lock(&self.pending).remove(&call_id) {
            Some(tx) => {
                let _ = tx.send(reply);
                true
            }
            None => false,
        }
    }
}

/// 等回复的请求的守卫。
pub(super) struct Pending<'a> {
    conn: &'a Conn,
    call_id: u64,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        lock(&self.conn.pending).remove(&self.call_id);
    }
}

/// 节点 `node_hello` 里报的东西。
struct Hello {
    protocol: u32,
    version: String,
    epoch: String,
    latest_seq: u64,
    hostname: Option<String>,
    agents: u32,
}

/// 只看帧的 `type`，再按类型解析（`RawValue` 不能放在内部打标签的枚举里）。
#[derive(Deserialize)]
struct Peek<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
}

/// 节点的事件帧，和节点自己 `/ws` 上的一样：`{"type":"event","seq":N,"event":{..}}`。
#[derive(Deserialize)]
struct EventIn<'a> {
    seq: u64,
    #[serde(borrow)]
    event: &'a RawValue,
}

/// 事件限速：令牌桶。
pub(super) struct Bucket {
    tokens: f64,
    at: Instant,
    per_sec: f64,
    burst: f64,
}

impl Bucket {
    /// 事件用的：每秒 [`EVENTS_PER_SEC`]，一下子 [`EVENT_BURST`]。
    pub(super) fn new() -> Self {
        Self::with(EVENTS_PER_SEC, EVENT_BURST)
    }

    pub(super) fn with(per_sec: f64, burst: f64) -> Self {
        Self {
            tokens: burst,
            at: Instant::now(),
            per_sec,
            burst,
        }
    }

    pub(super) fn take(&mut self) -> bool {
        self.take_at(Instant::now())
    }

    pub(super) fn take_at(&mut self, now: Instant) -> bool {
        let refill = now.duration_since(self.at).as_secs_f64() * self.per_sec;
        self.tokens = (self.tokens + refill).min(self.burst);
        self.at = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// 隔一阵最多记一次的警告。
struct Throttle(Option<Instant>);

impl Throttle {
    fn ready(&mut self) -> bool {
        let now = Instant::now();
        if self.0.is_some_and(|t| now.duration_since(t) < WARN_EVERY) {
            return false;
        }
        self.0 = Some(now);
        true
    }
}

/// 连接里会变的东西。
struct Link<'a> {
    app: &'a App,
    hub: &'a Hub,
    conn: &'a Conn,
    node_id: &'a str,
    epoch: String,
    /// 收到的最后一个事件序号（节点的序号）。
    last_seq: u64,
    bucket: Bucket,
    /// 节点发来的通知限速：超了的丢掉，不断开（通知不补发，丢几条不要紧）。
    alerts: Bucket,
    /// 通知超速的警告一分钟只记一次。
    alert_flood: Throttle,
    odd_frames: Throttle,
}

/// 处理一帧后怎么办。
enum Next {
    Continue,
    Close(u16),
}

pub(super) async fn run(app: App, hub: Arc<Hub>, record: NodeRecord, mut socket: WebSocket) {
    let mut closing = app.closing.subscribe();
    if *closing.borrow() {
        return;
    }
    let node_id = record.id.clone();
    let hello = match tokio::time::timeout(HELLO_WITHIN, read_hello(&mut socket)).await {
        Ok(Some(hello)) => hello,
        Ok(None) => {
            tracing::warn!(node = %node_id, "节点连上后第一帧不是 node_hello，断开");
            send_close(&mut socket, CLOSE_POLICY, "第一帧要是 node_hello").await;
            return;
        }
        Err(_) => {
            tracing::warn!(node = %node_id, "节点连上后 10 秒没发 node_hello，断开");
            send_close(&mut socket, CLOSE_POLICY, "10 秒内要发 node_hello").await;
            return;
        }
    };
    let now = ip_core::now_ms();
    let record = match hub
        .update(&node_id, |r| {
            r.hostname = hello.hostname.as_deref().and_then(clean_reported).or(r.hostname.take());
            r.version = clean_reported(&hello.version);
            r.agents = Some(hello.agents);
            r.last_seen_ms = now;
        })
        .await
    {
        Ok(Some(record)) => record,
        Ok(None) => {
            send_close(&mut socket, CLOSE_REVOKED, "节点已吊销").await;
            return;
        }
        Err(e) => {
            tracing::warn!(node = %node_id, "更新节点表失败：{e}");
            send_close(&mut socket, 1011, "总控读写节点表失败").await;
            return;
        }
    };
    if hello.protocol != NODE_PROTOCOL {
        refuse_incompatible(&hub, &mut socket, &record, hello.protocol).await;
        return;
    }
    lock(&hub.incompatible).remove(&node_id);
    let resume_from = hub.resume_from(&node_id, &hello.epoch, hello.latest_seq);

    let (out_tx, mut out_rx) = mpsc::channel::<String>(OUTBOX);
    let (close_tx, mut close_rx) = watch::channel(None);
    let conn = Arc::new(Conn {
        id: hub.next_conn.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        name: Mutex::new(record.name.clone()),
        out: out_tx,
        pending: Mutex::new(HashMap::new()),
        close: close_tx,
        status: Mutex::new(None),
    });
    let replaced = lock(&hub.live).insert(node_id.clone(), conn.clone());
    if let Some(old) = replaced {
        old.fail_all(&format!("节点 {} 断开了", record.name));
        old.close(CLOSE_REPLACED);
    }
    // 上面更新记录和登记连接之间可能刚被吊销：再看一眼。
    if !matches!(hub.record(&node_id).await, Ok(Some(_))) {
        forget(&mut lock(&hub.live), &conn, &node_id);
        send_close(&mut socket, CLOSE_REVOKED, "节点已吊销").await;
        return;
    }

    let welcome = HubFrame::Welcome {
        node_id: node_id.clone(),
        name: record.name.clone(),
        hub_name: hub.name.clone(),
        resume_from,
    };
    let welcome = serde_json::to_string(&welcome).unwrap_or_default();
    if socket.send(WsMessage::Text(welcome.into())).await.is_err() {
        disconnected(&app, &hub, &conn, &node_id).await;
        return;
    }
    tracing::info!(
        node = %node_id,
        name = %record.name,
        version = %hello.version,
        resumed = resume_from.is_some(),
        "节点连上了"
    );
    hub.changed(&record, false);
    {
        let live = lock(&hub.live);
        if live.get(&node_id).is_some_and(|c| c.id == conn.id) {
            hub.clear_offline_alert(&node_id);
        }
    }
    if resume_from.is_none() {
        hub.resync(&node_id);
    }

    let mut link = Link {
        app: &app,
        hub: &hub,
        conn: &conn,
        node_id: &node_id,
        epoch: hello.epoch,
        last_seq: resume_from.unwrap_or(hello.latest_seq),
        bucket: Bucket::new(),
        alerts: Bucket::with(ALERTS_PER_SEC, ALERT_BURST),
        alert_flood: Throttle(None),
        odd_frames: Throttle(None),
    };
    let mut ping = tokio::time::interval(Duration::from_secs(PING_EVERY_SECS));
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.tick().await;
    let mut last_inbound = Instant::now();
    let close = loop {
        tokio::select! {
            _ = closing.changed() => break Some((CLOSE_GOING_AWAY, "总控在关")),
            Ok(()) = close_rx.changed() => {
                let code = (*close_rx.borrow()).unwrap_or(CLOSE_GOING_AWAY);
                let reason = match code {
                    CLOSE_REVOKED => "节点已吊销",
                    CLOSE_REPLACED => "同一个节点又连上来一个连接",
                    _ => "",
                };
                break Some((code, reason));
            }
            Some(text) = out_rx.recv() => {
                if socket.send(WsMessage::Text(text.into())).await.is_err() {
                    break None;
                }
            }
            _ = ping.tick() => {
                if last_inbound.elapsed() >= Duration::from_secs(OFFLINE_AFTER_SECS) {
                    tracing::warn!(node = %node_id, "节点 {OFFLINE_AFTER_SECS} 秒没有任何回音，断开");
                    break Some((CLOSE_GOING_AWAY, "太久没有回音"));
                }
                if socket.send(WsMessage::Ping(Default::default())).await.is_err() {
                    break None;
                }
            }
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break None };
                last_inbound = Instant::now();
                match msg {
                    WsMessage::Text(text) => {
                        if let Next::Close(code) = link.handle(text.as_str()) {
                            break Some((code, "事件太多"));
                        }
                    }
                    WsMessage::Close(_) => break None,
                    _ => {}
                }
            }
        }
    };
    if let Some((code, reason)) = close {
        send_close(&mut socket, code, reason).await;
    }
    disconnected(&app, &hub, &conn, &node_id).await;
}

impl Link<'_> {
    fn handle(&mut self, text: &str) -> Next {
        let kind = match serde_json::from_str::<Peek>(text) {
            Ok(peek) => peek.kind,
            Err(e) => {
                self.odd(format_args!("看不懂的帧：{e}"));
                return Next::Continue;
            }
        };
        match kind.as_ref() {
            "event" => self.event(text),
            "result" => {
                match serde_json::from_str::<NodeFrame>(text) {
                    Ok(NodeFrame::Result {
                        call_id,
                        ok,
                        data,
                        error,
                    }) => {
                        let reply = if ok {
                            Ok(data.unwrap_or(Value::Null))
                        } else {
                            Err(error.unwrap_or_else(|| format!("节点 {} 处理出错", self.conn.name())))
                        };
                        if !self.conn.complete(call_id, reply) {
                            self.odd(format_args!("回复的 call_id {call_id} 不是在等的"));
                        }
                    }
                    Ok(_) => {}
                    Err(e) => self.odd(format_args!("回复格式不对：{e}")),
                }
                Next::Continue
            }
            "status" => {
                match serde_json::from_str::<NodeFrame>(text) {
                    Ok(NodeFrame::Status { status }) => self.status(status),
                    Ok(_) => {}
                    Err(e) => self.odd(format_args!("状态格式不对：{e}")),
                }
                Next::Continue
            }
            "alert" | "dismiss" => {
                match serde_json::from_str::<NodeFrame>(text) {
                    Ok(NodeFrame::Alert { alert }) => self.relay(Outgoing::Alert(alert)),
                    Ok(NodeFrame::Dismiss { tag }) => self.relay(Outgoing::Dismiss(tag)),
                    Ok(_) => {}
                    Err(e) => self.odd(format_args!("通知格式不对：{e}")),
                }
                Next::Continue
            }
            "lagged" => {
                tracing::info!(node = %self.node_id, "节点补不上断开期间的事件，让控制台重新拉");
                self.hub.resync(self.node_id);
                Next::Continue
            }
            other => {
                let other = other.to_string();
                self.odd(format_args!("不认识的帧类型 {other}"));
                Next::Continue
            }
        }
    }

    fn event(&mut self, text: &str) -> Next {
        if !self.bucket.take() {
            tracing::warn!(
                node = %self.node_id,
                "节点推的事件超过每秒 {EVENTS_PER_SEC} 个（一下子最多 {EVENT_BURST} 个），断开"
            );
            return Next::Close(CLOSE_POLICY);
        }
        let frame = match serde_json::from_str::<EventIn>(text) {
            Ok(frame) => frame,
            Err(e) => {
                self.odd(format_args!("事件格式不对：{e}"));
                return Next::Continue;
            }
        };
        if !frame.event.get().trim_start().starts_with('{') {
            self.odd(format_args!("事件不是对象"));
            return Next::Continue;
        }
        if frame.seq <= self.last_seq {
            return Next::Continue;
        }
        self.app.events.push_node(self.node_id, frame.event);
        self.last_seq = frame.seq;
        self.hub.received(self.node_id, &self.epoch, frame.seq);
        Next::Continue
    }

    /// 节点报了一次状态：比 [`MIN_STATUS_GAP`] 还密的丢掉，不可能的数去掉，记下来推给控制台。
    fn status(&mut self, status: HostStatus) {
        let now = Instant::now();
        {
            let mut last = lock(&self.conn.status);
            if last
                .as_ref()
                .is_some_and(|(_, at)| now.duration_since(*at) < MIN_STATUS_GAP)
            {
                return;
            }
            let status = status.sanitized(ip_core::now_ms());
            *last = Some((status, now));
        }
        if let Some(status) = self.conn.status() {
            self.hub.status(self.node_id, status);
        }
    }

    /// 节点的一条通知或撤销：限速，标签加节点前缀，通知的标题前面加节点名、打上 `node`、时间换成总控的，
    /// 交给总控的通知（各设备的设置、Web Push 照常）。
    fn relay(&mut self, out: Outgoing) {
        if !self.alerts.take() {
            if self.alert_flood.ready() {
                tracing::warn!(node = %self.node_id, "节点发的通知超过每秒 {ALERTS_PER_SEC} 条，多的丢掉（一分钟内不再记）");
            }
            return;
        }
        let out = match out {
            Outgoing::Alert(mut alert) => {
                alert.title = format!("【{}】{}", self.conn.name(), clip(&alert.title, MAX_ALERT_TITLE));
                alert.body = clip(&alert.body, MAX_ALERT_BODY);
                alert.tag = node_tag(self.node_id, &clip(&alert.tag, MAX_ALERT_TAG));
                alert.node = Some(self.node_id.to_string());
                alert.at_ms = ip_core::now_ms();
                Outgoing::Alert(alert)
            }
            Outgoing::Dismiss(tag) => Outgoing::Dismiss(node_tag(self.node_id, &clip(&tag, MAX_ALERT_TAG))),
        };
        self.app.notifier.send(out);
    }

    fn odd(&mut self, what: std::fmt::Arguments<'_>) {
        if self.odd_frames.ready() {
            tracing::warn!(node = %self.node_id, "节点发来的帧被忽略：{what}（一分钟内同类的不再记）");
        }
    }
}

/// 等第一帧 `node_hello`；第一帧是别的就返回 `None`。ping、pong 不算。
async fn read_hello(socket: &mut WebSocket) -> Option<Hello> {
    loop {
        match socket.recv().await? {
            Ok(WsMessage::Text(text)) => {
                return match serde_json::from_str::<NodeFrame>(text.as_str()) {
                    Ok(NodeFrame::NodeHello {
                        protocol,
                        version,
                        epoch,
                        latest_seq,
                        hostname,
                        agents,
                    }) => Some(Hello {
                        protocol,
                        version,
                        epoch,
                        latest_seq,
                        hostname,
                        agents,
                    }),
                    _ => None,
                };
            }
            Ok(WsMessage::Ping(_) | WsMessage::Pong(_)) => {}
            _ => return None,
        }
    }
}

async fn send_close(socket: &mut WebSocket, code: u16, reason: impl Into<Utf8Bytes>) {
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    let _ = socket.send(WsMessage::Close(Some(frame))).await;
}

/// 节点的 `/node` 协议版本和总控不同：记下来（节点页显示“版本不兼容”），断开它正连着的旧连接，
/// 用 `CLOSE_INCOMPATIBLE` 关掉这个连接，关闭原因里写明升级哪一边。
async fn refuse_incompatible(hub: &Hub, socket: &mut WebSocket, record: &NodeRecord, protocol: u32) {
    let side = if protocol < NODE_PROTOCOL { "节点" } else { "总控" };
    tracing::warn!(
        node = %record.id,
        name = %record.name,
        protocol,
        hub_protocol = NODE_PROTOCOL,
        "节点的 /node 协议版本和总控不同，不转发请求；要升级{side}"
    );
    lock(&hub.incompatible).insert(record.id.clone(), protocol);
    let old = lock(&hub.live).remove(&record.id);
    if let Some(old) = old {
        old.fail_all(&format!("节点 {} 断开了", record.name));
        old.close(CLOSE_REPLACED);
    }
    hub.changed(record, false);
    let reason = format!("/node 协议版本不同（总控 {NODE_PROTOCOL}，节点 {protocol}），请升级{side}");
    send_close(socket, CLOSE_INCOMPATIBLE, reason).await;
}

/// 如果这个连接还登记着，就去掉；返回它是不是还登记着（没被新连接替换、没被吊销）。
fn forget(live: &mut HashMap<String, Arc<Conn>>, conn: &Arc<Conn>, node_id: &str) -> bool {
    if live.get(node_id).is_some_and(|c| c.id == conn.id) {
        live.remove(node_id);
        true
    } else {
        false
    }
}

/// 连接断了：等着的请求都回错；还是这个节点当前的连接时，记最后在线时间、告诉控制台它离线了。
async fn disconnected(app: &App, hub: &Arc<Hub>, conn: &Arc<Conn>, node_id: &str) {
    let name = conn.name();
    conn.fail_all(&format!("节点 {name} 断开了"));
    {
        // 移除连接和登记离线计时器要一起完成，不能等写完数据库才开始计时。
        let mut live = lock(&hub.live);
        if !forget(&mut live, conn, node_id) {
            return;
        }
        hub.watch_offline(&app.notifier, node_id);
    }
    let now = ip_core::now_ms();
    match hub.update(node_id, |r| r.last_seen_ms = now).await {
        Ok(Some(record)) => hub.changed(&record, false),
        Ok(None) => {}
        Err(e) => tracing::warn!(node = %node_id, "记节点最后在线时间失败：{e}"),
    }
    tracing::info!(node = %node_id, name = %name, "节点断开了");
}
