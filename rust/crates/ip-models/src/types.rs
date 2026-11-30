//! 请求和流式事件的数据结构，按 OpenAI Chat Completions 的语义定义。

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatRequest {
    /// 端点内的模型名，例如 `deepseek-chat`。
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolSpec>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

impl ChatRequest {
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            tools: Vec::new(),
            max_tokens: None,
            temperature: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum ChatMessage {
    System {
        content: String,
    },
    User {
        content: String,
        /// 随这条消息给模型看的图片（人发的附件，`docs/ip/m2-spec.md` D-51）。只在端点能看图时有；
        /// 发给端点时这条消息的 `content` 换成文字加图片的几段。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<ImageInput>,
    },
    Assistant {
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty", with = "wire_tool_calls")]
        tool_calls: Vec<ToolCall>,
    },
    Tool {
        tool_call_id: String,
        content: String,
    },
}

impl ChatMessage {
    /// 一条只有文字的 user 消息。
    pub fn user(content: impl Into<String>) -> Self {
        Self::User {
            content: content.into(),
            images: Vec::new(),
        }
    }
}

/// 交给模型看的一张图（D-51）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInput {
    /// 如 `image/png`。
    pub mime: String,
    pub data_base64: String,
}

impl ImageInput {
    /// `data:` 地址，Chat Completions 和 Responses 都收这种写法。
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data_base64)
    }
}

/// 一个可供模型调用的工具。`parameters` 是 JSON Schema。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

/// 模型发起的一次工具调用。`arguments` 是模型给出的 JSON 字符串，可能不合法，由执行方校验。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    /// 命中提示前缀缓存的 token 数（端点支持时）。
    pub cached_tokens: u32,
    /// 这次写进提示前缀缓存的 token 数（端点报告时，如 OpenAI 的 `cache_write_tokens`）。
    /// OpenAI 按输入价的 1.25 倍另收，见 [`crate::Price::cache_write`]。旧数据里没有这一项，读出来是 0。
    #[serde(default)]
    pub cache_write_tokens: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    Stop,
    ToolCalls,
    Length,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StreamEvent {
    /// 一段新生成的文字。
    TextDelta(String),
    /// 一个完整的工具调用（参数已拼接完）。
    ToolCall(ToolCall),
    /// 本次生成结束。
    Done { finish: FinishReason, usage: Option<Usage> },
    /// 端点限流了（HTTP 429），等 `wait_ms` 毫秒后第 `attempt` 次重试（`docs/ip/m2-spec.md` D-62）。
    /// 只在还没收到任何输出时出现；调用方拿它给人看，不用做什么，重试由客户端自己做。
    RateLimited { wait_ms: u64, attempt: u32 },
}

/// OpenAI 线上格式把工具调用包在 `{"type":"function","function":{...}}` 里。
mod wire_tool_calls {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::ToolCall;

    #[derive(Serialize, Deserialize)]
    struct Wire {
        id: String,
        #[serde(rename = "type")]
        kind: String,
        function: Function,
    }

    #[derive(Serialize, Deserialize)]
    struct Function {
        name: String,
        arguments: String,
    }

    pub fn serialize<S: Serializer>(calls: &[ToolCall], serializer: S) -> Result<S::Ok, S::Error> {
        let wire: Vec<Wire> = calls
            .iter()
            .map(|call| Wire {
                id: call.id.clone(),
                kind: "function".into(),
                function: Function {
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                },
            })
            .collect();
        wire.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ToolCall>, D::Error> {
        let wire = Vec::<Wire>::deserialize(deserializer)?;
        Ok(wire
            .into_iter()
            .map(|call| ToolCall {
                id: call.id,
                name: call.function.name,
                arguments: call.function.arguments,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assistant_tool_calls_use_the_openai_shape() {
        let message = ChatMessage::Assistant {
            content: None,
            tool_calls: vec![ToolCall {
                id: "c1".into(),
                name: "shell".into(),
                arguments: "{}".into(),
            }],
        };
        let json = serde_json::to_value(&message).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"role": "assistant", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "shell", "arguments": "{}"}}]})
        );
        assert_eq!(serde_json::from_value::<ChatMessage>(json).unwrap(), message);
    }
}
