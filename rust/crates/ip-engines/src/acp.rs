//! Agent Client Protocol（ACP，<https://agentclientprotocol.com>，协议版本 1）客户端的最小实现：
//! 和子进程用标准输入输出逐行交换 JSON-RPC 2.0 消息（`docs/ip/m2-spec.md` D-65）。
//!
//! ip 在这里是“客户端”（相当于编辑器），子进程是 ACP 的“智能体”。智能体会在一次请求还没回复时
//! 反过来发通知（`session/update`）和请求（`session/request_permission` 等），由 [`Client`] 处理。
//!
//! Codex 的 app-server（`codex app-server`）也是逐行的 JSON-RPC 2.0，只是线上不要求 `"jsonrpc"` 字段
//! （带上也认，2026-12-13 用 codex-cli 0.177.4 核对过），所以 [`Conn`] 两边共用。

use std::fmt;

use ip_runtime::engine::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

/// 本实现说的协议版本。
pub(crate) const PROTOCOL_VERSION: u64 = 1;

/// JSON-RPC 的“方法不存在”。
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
/// ACP 约定的“要先登录”（Antigravity 的文档里写的是 `Authentication required`，代码 -32000）。
pub(crate) const AUTH_REQUIRED: i64 = -32000;

/// 对方回的错误，或者连接本身出了问题。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RpcError {
    /// 对方回了 JSON-RPC 错误。
    Remote { code: i64, message: String },
    /// 读写失败、对方提前退出、回了认不出的东西。
    Io(String),
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Remote { code, message } => write!(f, "{message}（{code}）"),
            Self::Io(e) => f.write_str(e),
        }
    }
}

/// 智能体反过来发来的东西怎么处理。
pub(crate) trait Client: Send {
    /// 智能体的请求：回结果或错误。要人批准的请求按规则答复；对上 `action_approvals` 的要等人选（D-67，backlog E-20），
    /// 等的时候智能体也在等这个回复，不会再发别的请求。
    fn on_request<'a>(&'a mut self, method: &'a str, params: &'a Value) -> BoxFuture<'a, Result<Value, RpcError>>;
    /// 智能体的通知（主要是 `session/update`）。
    fn on_notification<'a>(&'a mut self, method: &'a str, params: &'a Value) -> BoxFuture<'a, ()>;
    /// [`Conn::serve`] 该不该停：等的那件事有没有结束。
    fn done(&self) -> bool {
        false
    }
}

/// 一条 ACP 连接。
pub(crate) struct Conn {
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

impl Conn {
    pub(crate) fn new(stdin: ChildStdin, stdout: ChildStdout) -> Self {
        Self {
            stdin,
            lines: BufReader::new(stdout).lines(),
            next_id: 0,
        }
    }

    async fn write(&mut self, message: &Value) -> Result<(), RpcError> {
        let mut line = message.to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| RpcError::Io(format!("写给智能体失败：{e}")))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| RpcError::Io(format!("写给智能体失败：{e}")))
    }

    /// 发一个请求，等它的回复；等的时候把智能体发来的通知和请求交给 `client`。
    pub(crate) async fn call(
        &mut self,
        method: &str,
        params: Value,
        client: &mut dyn Client,
    ) -> Result<Value, RpcError> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?;
        loop {
            if let Some(reply) = self.next(Some(id), method, client).await? {
                return reply;
            }
        }
    }

    /// 不发请求，只处理对方发来的消息，直到 `client.done()`（Codex app-server 的一轮：`turn/start` 马上回复，
    /// 之后靠通知推进，`turn/completed` 才算完）。
    pub(crate) async fn serve(&mut self, what: &str, client: &mut dyn Client) -> Result<(), RpcError> {
        while !client.done() {
            self.next(None, what, client).await?;
        }
        Ok(())
    }

    /// 读一条消息并处理：请求交给 `client` 答，通知交给 `client` 记；是 `waiting` 那个请求的回复时返回它。
    async fn next(
        &mut self,
        waiting: Option<u64>,
        what: &str,
        client: &mut dyn Client,
    ) -> Result<Option<Result<Value, RpcError>>, RpcError> {
        let line = match self.lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => return Err(RpcError::Io(format!("智能体在 {what} 结束之前退出了"))),
            Err(e) => return Err(RpcError::Io(format!("读智能体的输出失败：{e}"))),
        };
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
            if !line.trim().is_empty() {
                tracing::debug!(line, "智能体输出了非 JSON 的一行");
            }
            return Ok(None);
        };
        let incoming_method = message.get("method").and_then(Value::as_str);
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match (message.get("id"), incoming_method) {
            // 智能体发来的请求：一定要回，不然它会一直等。
            (Some(rid), Some(m)) => {
                let reply = match client.on_request(m, &params).await {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": rid, "result": result}),
                    Err(RpcError::Remote { code, message }) => {
                        json!({"jsonrpc": "2.0", "id": rid, "error": {"code": code, "message": message}})
                    }
                    Err(RpcError::Io(message)) => {
                        json!({"jsonrpc": "2.0", "id": rid, "error": {"code": -32603, "message": message}})
                    }
                };
                self.write(&reply).await?;
            }
            (None, Some(m)) => client.on_notification(m, &params).await,
            (Some(rid), None) if waiting.is_some() && rid.as_u64() == waiting => {
                if let Some(error) = message.get("error") {
                    return Ok(Some(Err(RpcError::Remote {
                        code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                        message: error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("未知错误")
                            .to_string(),
                    })));
                }
                return Ok(Some(Ok(message.get("result").cloned().unwrap_or(Value::Null))));
            }
            _ => tracing::debug!(line, "忽略 JSON-RPC 消息"),
        }
        Ok(None)
    }

    /// 发一个通知（不等回复），比如 Codex app-server 的 `initialized`。
    pub(crate) async fn notify(&mut self, method: &str, params: Value) -> Result<(), RpcError> {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .await
    }
}

/// `initialize` 的参数：不提供文件和终端能力（智能体用自己的工具），也不提供终端登录。
pub(crate) fn initialize_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": {"readTextFile": false, "writeTextFile": false},
            "terminal": false,
        },
        "clientInfo": {
            "name": "intelligent-position",
            "title": "intelligent-position",
            "version": env!("CARGO_PKG_VERSION"),
        },
    })
}

/// `initialize` 回来的、这里用得上的能力。
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct AgentCaps {
    pub load_session: bool,
    pub resume: bool,
    pub mcp_http: bool,
}

impl AgentCaps {
    pub(crate) fn from_initialize(result: &Value) -> Result<Self, String> {
        let version = result.get("protocolVersion").and_then(Value::as_u64);
        if version != Some(PROTOCOL_VERSION) {
            return Err(format!(
                "智能体说的 ACP 协议版本是 {}，这里只支持 {PROTOCOL_VERSION}",
                version.map_or_else(|| "（没给）".to_string(), |v| v.to_string())
            ));
        }
        let caps = result.get("agentCapabilities").cloned().unwrap_or(Value::Null);
        Ok(Self {
            load_session: caps.get("loadSession").and_then(Value::as_bool).unwrap_or(false),
            resume: caps
                .get("sessionCapabilities")
                .and_then(|s| s.get("resume"))
                .is_some_and(|r| !r.is_null()),
            mcp_http: caps
                .get("mcpCapabilities")
                .and_then(|m| m.get("http"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

/// 一段内容（`ContentBlock` 或工具调用里的 `content` 项）里的文字。
pub(crate) fn content_text(v: &Value) -> String {
    match v {
        Value::Array(items) => items
            .iter()
            .map(content_text)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(o) => match o.get("type").and_then(Value::as_str) {
            Some("text") => o.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
            // 工具调用里的 `{type: "content", content: {...}}`。
            Some("content") => o.get("content").map(content_text).unwrap_or_default(),
            Some("diff") => format!(
                "改了 {}",
                o.get("path").and_then(Value::as_str).unwrap_or("（没给路径）")
            ),
            Some("terminal") => "[终端输出]".to_string(),
            Some("image") => "[图片]".to_string(),
            Some(other) => format!("[{other}]"),
            None => String::new(),
        },
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_and_version() {
        let caps = AgentCaps::from_initialize(&json!({
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": true,
                "mcpCapabilities": {"http": true, "sse": false},
                "sessionCapabilities": {"resume": {}},
            },
            "authMethods": [],
        }))
        .unwrap();
        assert_eq!(
            caps,
            AgentCaps {
                load_session: true,
                resume: true,
                mcp_http: true
            }
        );
        assert_eq!(
            AgentCaps::from_initialize(&json!({"protocolVersion": 1})).unwrap(),
            AgentCaps::default()
        );
        assert!(AgentCaps::from_initialize(&json!({"protocolVersion": 2})).is_err());
    }

    #[test]
    fn content_text_reads_blocks_and_tool_content() {
        let v = json!([
            {"type": "content", "content": {"type": "text", "text": "第一行"}},
            {"type": "diff", "path": "/w/a.rs", "oldText": null, "newText": "x"},
            {"type": "terminal", "terminalId": "t1"},
        ]);
        assert_eq!(content_text(&v), "第一行\n改了 /w/a.rs\n[终端输出]");
        assert_eq!(content_text(&json!({"type": "text", "text": "好"})), "好");
    }
}
