//! 节点连总控（`docs/ip/multi-node.md`，`docs/ip/m2-spec.md` D-68）：主动连总控的 `/node`，
//! 执行总控转来的请求，把自己的运行时事件推给总控；断了按 1 秒起翻倍、最多 30 秒重连，被吊销后 10 分钟试一次。
//!
//! - 连接带 `Authorization: Bearer <节点令牌>`，不带 `Origin`（总控见到 `Origin` 就拒绝，防浏览器冒充节点）。
//! - 连上后先发 [`NodeFrame::NodeHello`]，等总控回 [`HubFrame::Welcome`]；总控给了 `resume_from` 就从那之后补发事件，
//!   补不上发 [`NodeFrame::Lagged`]。之后按序号推运行时事件，原样用本机 `/ws` 的事件帧，重复的按序号跳过。
//! - 总控转来的请求（[`HubFrame::Call`]）各开一个任务处理，权限取总控给的和 `node.max_scope` 里低的那个，
//!   回复经一个通道交给唯一的写端，不挡事件推送。
//! - 握手回 401 或总控用 [`CLOSE_REVOKED`] 关连接：令牌无效或被吊销，10 分钟后再试；[`CLOSE_INCOMPATIBLE`]：
//!   协议版本不同，也是 10 分钟后再试。其他断开按退避重连，收到过 `welcome` 的连接断了从 1 秒重新算。
//! - 收到 `welcome` 后马上报一次 CPU、内存、磁盘（[`NodeFrame::Status`]），之后每 15 秒一次（第 2 步）。
//! - 这台的通知（通知规则挑出来的、定时任务重试后仍失败的）转给总控，由总控按各设备的设置推（第 3 步）；
//!   连着总控的节点自己不发 Web Push（[`crate::App::start_notifications`]）。
//! - 一直在读，tungstenite 才会回总控的 ping；总控太久没动静（含 ping）就当断了，重连。
//! - wss 复用 Slack 的 HTTP CONNECT 隧道，每次重连重新建立隧道。明文 ws 只允许本机和 Tailscale，仍直连。
//!
//! 令牌不进日志：报错里只写总控地址、HTTP 状态码和关闭码。

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use ip_connectors::WsConnector;
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, header};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::App;
use crate::config::NodeConfig;
use crate::events::{EventLog, Stamped};
use crate::host_status::{STATUS_EVERY_SECS, Sampler};
use crate::node_wire::{
    CLOSE_INCOMPATIBLE, CLOSE_REVOKED, HubCaller, HubFrame, JoinRequest, JoinResponse, NODE_PROTOCOL, NodeFrame,
    OFFLINE_AFTER_SECS, PING_EVERY_SECS,
};
use crate::notify::Outgoing;

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// 节点连总控要用的东西，挂在 [`App`] 上（`app.node_link`）。
pub struct NodeLink {
    pub config: NodeConfig,
    /// 节点令牌（从 `node.token_env` 读出），不进日志。
    pub token: String,
}

impl std::fmt::Debug for NodeLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeLink")
            .field("hub_url", &self.config.hub_url)
            .field("token", &"<隐去>")
            .finish()
    }
}

/// 各种等待时间。测试里调短。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Delays {
    /// 断开后第一次重连前等多久，之后每次翻倍。
    pub(crate) first: Duration,
    /// 重连最多等多久。
    pub(crate) max: Duration,
    /// 令牌无效、被吊销或协议版本不同时，多久再试一次。
    pub(crate) refused: Duration,
    /// TCP、TLS 和 WebSocket 握手最多等多久。
    pub(crate) handshake: Duration,
    /// 发了 `node_hello` 后等 `welcome` 最多等多久。
    pub(crate) welcome: Duration,
    /// 总控这么久没有任何动静（总控每 15 秒 ping 一次）就当连接断了。
    pub(crate) silent: Duration,
    /// 收到 `welcome` 后多久发第一次状态（第 2 步），之后每 `status_every` 一次。
    pub(crate) status_first: Duration,
    pub(crate) status_every: Duration,
}

impl Default for Delays {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(1),
            max: Duration::from_secs(30),
            refused: Duration::from_secs(10 * 60),
            handshake: Duration::from_secs(15),
            welcome: Duration::from_secs(10),
            silent: Duration::from_secs(OFFLINE_AFTER_SECS + PING_EVERY_SECS),
            status_first: Duration::ZERO,
            status_every: Duration::from_secs(STATUS_EVERY_SECS),
        }
    }
}

/// 起连总控的后台任务，服务关闭（`app.closing`）时停下。
pub fn spawn(app: App, link: Arc<NodeLink>) {
    spawn_with(app, link, Delays::default());
}

pub(crate) fn spawn_with(app: App, link: Arc<NodeLink>, delays: Delays) -> tokio::task::JoinHandle<()> {
    // 明文节点令牌只能在原先信任的本机或 Tailscale 链路上传送，不能交给环境代理。
    let proxy = link
        .config
        .hub_url
        .trim()
        .starts_with("https://")
        .then(WsConnector::from_env);
    tokio::spawn(run(app, link, delays, proxy))
}

/// 一次连接是怎么结束的。
#[derive(Debug)]
enum Outcome {
    /// 服务要关了。
    Closing,
    /// 握手 401，或总控用 [`CLOSE_REVOKED`] 关了连接。
    Refused,
    /// 总控用 [`CLOSE_INCOMPATIBLE`] 关了连接。
    Incompatible(String),
    /// 其他断开：连不上、网络断了、总控重启。`welcomed` 表示这次连接收到过 `welcome`。
    Dropped { welcomed: bool, reason: String },
}

struct Endpoint {
    url: String,
    proxy: Option<WsConnector>,
}

async fn run(app: App, link: Arc<NodeLink>, delays: Delays, proxy: Option<WsConnector>) {
    let url = match crate::node_wire::node_ws_url(&link.config.hub_url) {
        Ok(url) => url,
        Err(e) => {
            tracing::error!(error = %e, "node.hub_url 不对，不连总控");
            return;
        }
    };
    let endpoint = Endpoint { url, proxy };
    let hostname = hostname().await;
    // 先取一次样垫底，连上后第一次报的就有 CPU 的比例。
    let mut sampler = Sampler::new(app.disk_path());
    sampler.sample(ip_core::now_ms());
    let mut closing = app.closing.subscribe();
    let mut backoff = delays.first;
    loop {
        if *closing.borrow() {
            return;
        }
        let wait = match session(
            &app,
            &link,
            &endpoint,
            hostname.as_deref(),
            &delays,
            &mut closing,
            &mut sampler,
        )
        .await
        {
            Outcome::Closing => return,
            Outcome::Refused => {
                tracing::error!(
                    hub = %link.config.hub_url,
                    "节点令牌无效或已被总控吊销；{}后再试，或在总控上重新生成加入码后运行 ip node leave、ip node join",
                    minutes(delays.refused)
                );
                delays.refused
            }
            Outcome::Incompatible(reason) => {
                tracing::error!(
                    hub = %link.config.hub_url,
                    node_protocol = NODE_PROTOCOL,
                    reason = %reason,
                    "总控和这台节点的 /node 协议版本不同，总控不转发请求：把版本旧的一边（ip 程序）升级到一样新；{}后再试",
                    minutes(delays.refused)
                );
                delays.refused
            }
            Outcome::Dropped { welcomed, reason } => {
                if welcomed {
                    backoff = delays.first;
                }
                let wait = backoff;
                backoff = (backoff * 2).min(delays.max);
                tracing::warn!(
                    hub = %link.config.hub_url,
                    reason = %reason,
                    retry_in_ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX),
                    "和总控的连接断了，稍后重连"
                );
                wait
            }
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = until_closing(&mut closing) => return,
        }
    }
}

/// 等到服务要关。`wait_for` 给的引用不能跨 await 留着，在这里就放掉。
async fn until_closing(closing: &mut watch::Receiver<bool>) {
    let _ = closing.wait_for(|c| *c).await;
}

fn minutes(d: Duration) -> String {
    let secs = d.as_secs();
    if secs >= 60 && secs.is_multiple_of(60) {
        format!(" {} 分钟", secs / 60)
    } else {
        format!(" {secs} 秒")
    }
}

/// 连一次总控，一直服务到断开。
async fn session(
    app: &App,
    link: &NodeLink,
    endpoint: &Endpoint,
    hostname: Option<&str>,
    delays: &Delays,
    closing: &mut watch::Receiver<bool>,
    sampler: &mut Sampler,
) -> Outcome {
    let dropped = |reason: String| Outcome::Dropped {
        welcomed: false,
        reason,
    };
    let url = endpoint.url.as_str();
    let mut request = match url.into_client_request() {
        Ok(r) => r,
        Err(e) => return dropped(format!("总控地址不对：{e}")),
    };
    let Ok(mut auth) = HeaderValue::from_str(&format!("Bearer {}", link.token)) else {
        // 不把令牌写进报错。
        return Outcome::Refused;
    };
    auth.set_sensitive(true);
    request.headers_mut().insert(header::AUTHORIZATION, auth);
    // 每次重连都新建隧道。CONNECT 只拿到目标地址，节点令牌仅用于隧道内的升级请求。
    // 代理拒绝或断开按网络故障重试，不能误当成总控拒绝了节点令牌。
    let connect = async {
        let tunnel = match &endpoint.proxy {
            Some(proxy) => proxy.tunnel_for(request.uri()).await.map_err(dropped)?,
            None => None,
        };
        let handshake = match tunnel {
            Some((stream, via)) => {
                tracing::debug!(proxy = %via, "已建立到总控的代理隧道");
                tokio_tungstenite::client_async_tls_with_config(request, stream, None, None).await
            }
            None => tokio_tungstenite::connect_async(request).await,
        };
        match handshake {
            Ok((ws, _)) => Ok(ws),
            Err(tungstenite::Error::Http(resp)) if resp.status().as_u16() == 401 => Err(Outcome::Refused),
            Err(tungstenite::Error::Http(resp)) => Err(dropped(format!("总控回 HTTP {}（{url}）", resp.status()))),
            Err(e) => Err(dropped(format!("连不上 {url}：{e}"))),
        }
    };
    let mut ws = tokio::select! {
        r = tokio::time::timeout(delays.handshake, connect) => match r {
            Ok(Ok(ws)) => ws,
            Ok(Err(outcome)) => return outcome,
            Err(_) => return dropped(format!("连 {url} 超过 {} 秒没连上", delays.handshake.as_secs())),
        },
        () = until_closing(closing) => return Outcome::Closing,
    };

    // 先收听再取最新序号，两步之间来的事件不会漏；重复的按序号跳过。
    let log = app.events.clone();
    log.start_pump(app.runtime().subscribe());
    let mut events = log.subscribe();
    let hello_seq = log.latest();
    let hello = NodeFrame::NodeHello {
        protocol: NODE_PROTOCOL,
        version: env!("CARGO_PKG_VERSION").to_string(),
        epoch: log.epoch().to_string(),
        latest_seq: hello_seq,
        hostname: hostname.map(String::from),
        agents: u32::try_from(app.runtime().agents().len()).unwrap_or(u32::MAX),
    };
    if let Err(e) = send_frame(&mut ws, &hello).await {
        return dropped(format!("发 node_hello 失败：{e}"));
    }

    // 等 welcome。
    let deadline = Instant::now() + delays.welcome;
    let resume_from = loop {
        tokio::select! {
            () = tokio::time::sleep_until(deadline) => {
                let _ = ws.send(Message::Close(None)).await;
                return dropped(format!("总控 {} 秒内没有回 welcome", delays.welcome.as_secs()));
            }
            () = until_closing(closing) => {
                let _ = ws.send(Message::Close(None)).await;
                return Outcome::Closing;
            }
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<HubFrame>(&text) {
                    Ok(HubFrame::Welcome { node_id, name, hub_name, resume_from }) => {
                        tracing::info!(
                            hub = %link.config.hub_url,
                            node_id = %node_id,
                            "已连上总控「{hub_name}」，在总控上叫「{name}」"
                        );
                        break resume_from;
                    }
                    // 总控要先回 welcome 才转发请求；万一先来了，不处理。
                    Ok(HubFrame::Call { .. }) => tracing::warn!("总控在 welcome 之前转来了请求，忽略"),
                    Err(e) => tracing::warn!(error = %e, "总控发来看不懂的帧，忽略"),
                },
                Some(Ok(Message::Close(frame))) => return closed(frame, false),
                Some(Ok(_)) => {}
                Some(Err(e)) => return dropped(format!("读总控的帧出错：{e}")),
                None => return dropped("总控断开了连接".into()),
            },
        }
    };
    let welcomed = |reason: String| Outcome::Dropped { welcomed: true, reason };

    // 已经发给总控的最后一个序号。
    let mut last = hello_seq;
    if let Some(from) = resume_from {
        match log.since(from) {
            Ok(frames) => {
                last = from;
                if let Err(e) = send_events(&mut ws, &frames, &mut last).await {
                    return welcomed(format!("补发事件失败：{e}"));
                }
            }
            Err(_) => {
                // 总控要的那段不在了（或者是别的启动的序号）：从现在起推，让总控叫控制台重新拉。
                last = log.latest();
                if let Err(e) = send_frame(&mut ws, &NodeFrame::Lagged).await {
                    return welcomed(format!("发 lagged 失败：{e}"));
                }
            }
        }
    }

    let (out_tx, mut out_rx) = mpsc::channel::<NodeFrame>(256);
    // 这台的通知交给总控推（第 3 步）。断开期间的不补发，和本机控制台一样。
    let mut alerts = app.notifier.subscribe();
    let mut heard = Instant::now();
    let mut status_tick = tokio::time::interval_at(Instant::now() + delays.status_first, delays.status_every);
    status_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            alert = alerts.recv() => {
                let frame = match alert {
                    Ok(out) => match out.as_ref() {
                        Outgoing::Alert(alert) => NodeFrame::Alert { alert: alert.clone() },
                        Outgoing::Dismiss(tag) => NodeFrame::Dismiss { tag: tag.clone() },
                    },
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!(skipped = n, "给总控转通知跟不上，跳过了一些");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => return Outcome::Closing,
                };
                if let Err(e) = send_frame(&mut ws, &frame).await {
                    return welcomed(format!("转通知失败：{e}"));
                }
            }
            _ = status_tick.tick() => {
                let status = NodeFrame::Status { status: sampler.sample(ip_core::now_ms()) };
                if let Err(e) = send_frame(&mut ws, &status).await {
                    return welcomed(format!("报状态失败：{e}"));
                }
            }
            () = until_closing(closing) => {
                let _ = ws.send(Message::Close(None)).await;
                return Outcome::Closing;
            }
            () = tokio::time::sleep_until(heard + delays.silent) => {
                return welcomed(format!("总控 {} 秒没有任何动静", delays.silent.as_secs()));
            }
            msg = ws.next() => {
                heard = Instant::now();
                match msg {
                    Some(Ok(Message::Text(text))) => on_text(app, link, &text, &out_tx),
                    Some(Ok(Message::Close(frame))) => return closed(frame, true),
                    // ping 由 tungstenite 在读的时候自动回。
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return welcomed(format!("读总控的帧出错：{e}")),
                    None => return welcomed("总控断开了连接".into()),
                }
            }
            Some(frame) = out_rx.recv() => {
                if let Err(e) = send_frame(&mut ws, &frame).await {
                    return welcomed(format!("发回复失败：{e}"));
                }
            }
            event = events.recv() => {
                let sent = match event {
                    Ok(stamped) if stamped.seq <= last => Ok(()),
                    Ok(stamped) if stamped.seq == last + 1 => send_events(&mut ws, &[stamped], &mut last).await,
                    // 序号不连续（转发任务丢过事件）或这里跟不上：先从留着的事件里补。
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => catch_up(&mut ws, &log, &mut last).await,
                    // 发送端跟着 App 一直在，不会关。
                    Err(broadcast::error::RecvError::Closed) => return Outcome::Closing,
                };
                if let Err(e) = sent {
                    return welcomed(format!("推事件失败：{e}"));
                }
            }
        }
    }
}

/// 处理总控发来的一帧文字。
fn on_text(app: &App, link: &NodeLink, text: &str, out: &mpsc::Sender<NodeFrame>) {
    match serde_json::from_str::<HubFrame>(text) {
        Ok(HubFrame::Call {
            call_id,
            caller,
            request,
        }) => {
            let caller = HubCaller {
                name: caller.name,
                scope: crate::node_wire::lower_scope(caller.scope, link.config.max_scope),
            };
            let app = app.clone();
            let out = out.clone();
            // 发消息可能要等收件箱，放到独立任务里，不挡事件推送。
            tokio::spawn(async move {
                let frame = result_frame(call_id, crate::ws::dispatch_from_hub(&app, caller, *request).await);
                let _ = out.send(frame).await;
            });
        }
        Ok(HubFrame::Welcome { .. }) => tracing::warn!("总控又发了一次 welcome，忽略"),
        Err(e) => {
            // 多半是总控比节点新，转来了这台节点不认识的请求：认得出 call_id 就回错，总控那边不用干等到超时。
            let call_id = serde_json::from_str::<serde_json::Value>(text)
                .ok()
                .filter(|v| v["type"] == "call")
                .and_then(|v| v["call_id"].as_u64());
            match call_id {
                Some(call_id) => {
                    let frame = result_frame(
                        call_id,
                        Err(format!(
                            "节点看不懂这个请求（{e}）；节点的 ip 程序可能比总控旧，升级节点后再试"
                        )),
                    );
                    let out = out.clone();
                    tokio::spawn(async move {
                        let _ = out.send(frame).await;
                    });
                }
                None => tracing::warn!(error = %e, "总控发来看不懂的帧，忽略"),
            }
        }
    }
}

fn result_frame(call_id: u64, result: Result<serde_json::Value, String>) -> NodeFrame {
    match result {
        Ok(data) => NodeFrame::Result {
            call_id,
            ok: true,
            data: Some(data),
            error: None,
        },
        Err(error) => NodeFrame::Result {
            call_id,
            ok: false,
            data: None,
            error: Some(error),
        },
    }
}

/// 总控关了连接：看关闭码。
fn closed(frame: Option<CloseFrame>, welcomed: bool) -> Outcome {
    let code = frame.as_ref().map(|f| u16::from(f.code));
    let reason = frame.as_ref().map(|f| f.reason.to_string()).unwrap_or_default();
    match code {
        Some(CLOSE_REVOKED) => Outcome::Refused,
        Some(CLOSE_INCOMPATIBLE) => Outcome::Incompatible(reason),
        Some(code) => Outcome::Dropped {
            welcomed,
            reason: format!("总控关闭了连接（{code} {reason}）"),
        },
        None => Outcome::Dropped {
            welcomed,
            reason: "总控关闭了连接".into(),
        },
    }
}

async fn send_frame(ws: &mut Ws, frame: &NodeFrame) -> Result<(), tungstenite::Error> {
    let text = serde_json::to_string(frame).expect("节点帧总能序列化");
    ws.send(Message::Text(text.into())).await
}

/// 按顺序发序号比 `last` 大的事件帧，发完更新 `last`。
async fn send_events(ws: &mut Ws, frames: &[Stamped], last: &mut u64) -> Result<(), tungstenite::Error> {
    for stamped in frames {
        if stamped.seq <= *last {
            continue;
        }
        ws.feed(Message::Text(stamped.frame.as_str().into())).await?;
        *last = stamped.seq;
    }
    ws.flush().await
}

/// 从留着的事件里补上 `last` 之后的；补不上发 `lagged`，从最新的接着推。
async fn catch_up(ws: &mut Ws, log: &EventLog, last: &mut u64) -> Result<(), tungstenite::Error> {
    match log.since(*last) {
        Ok(frames) => send_events(ws, &frames, last).await,
        Err(_) => {
            *last = log.latest();
            send_frame(ws, &NodeFrame::Lagged).await
        }
    }
}

/// 这台主机的主机名，只用来在总控的节点页上显示。读不到时没有。
pub async fn hostname() -> Option<String> {
    for path in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
        if let Ok(text) = tokio::fs::read_to_string(path).await {
            let name = text.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    std::env::var("HOSTNAME").ok().filter(|h| !h.trim().is_empty())
}

/// 用加入码在总控上换节点令牌（`ip node join` 用）：`POST {base}/node/join`。`base` 是 [`crate::node_wire::base_url`]
/// 规整过的总控地址。走 reqwest，照常读代理环境变量。
pub async fn join(base: &str, code: &str, hostname: Option<String>) -> Result<JoinResponse, String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{base}/node/join");
    let body = JoinRequest {
        code: code.trim().to_string(),
        hostname,
    };
    let resp = http
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("连不上 {url}：{}", with_sources(&e)))?;
    let status = resp.status();
    if status.is_success() {
        return resp
            .json::<JoinResponse>()
            .await
            .map_err(|e| format!("总控的回复看不懂（{e}）；总控的 ip 程序可能太旧"));
    }
    let error = resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from));
    Err(match (status.as_u16(), error) {
        (404 | 405, _) => format!("{url} 回 HTTP {status}：总控没有打开 hub:，或者地址不对"),
        (_, Some(e)) => format!("总控拒绝加入（HTTP {}）：{e}", status.as_u16()),
        (_, None) => format!("总控拒绝加入（HTTP {status}）"),
    })
}

/// 错误连同它的起因（reqwest 自己的说法只有“error sending request”）。
fn with_sources(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        text.push_str(&format!("：{s}"));
        source = s.source();
    }
    text
}

#[cfg(test)]
mod tests;
