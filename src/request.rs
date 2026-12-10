use serde_json::{Map, Value, json};

use crate::config::{ConfigError, Provider};

const DEFAULT_ANTHROPIC_MAX_TOKENS: u32 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatProtocol {
    OpenAiChat,
    OpenAiResponses,
    Anthropic,
}

impl ChatProtocol {
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "openai" | "openai-chat" => Ok(Self::OpenAiChat),
            "responses" | "openai-responses" => Ok(Self::OpenAiResponses),
            "anthropic" => Ok(Self::Anthropic),
            other => Err(ConfigError::usage(format!(
                "unsupported provider '{other}' (expected 'openai-chat', 'openai-responses', or 'anthropic')"
            ))),
        }
    }

    pub fn provider(self) -> Provider {
        match self {
            Self::OpenAiChat | Self::OpenAiResponses => Provider::OpenAi,
            Self::Anthropic => Provider::Anthropic,
        }
    }

    pub fn endpoint(self, base_url: &str) -> String {
        let path = match self {
            Self::OpenAiChat => "chat/completions",
            Self::OpenAiResponses => "responses",
            Self::Anthropic => "messages",
        };
        format!("{base_url}/{path}")
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub prompt: String,
    pub system: Option<String>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    pub stream: bool,
}

pub fn build_chat_body(protocol: ChatProtocol, req: &ChatRequest) -> String {
    let payload = match protocol {
        ChatProtocol::OpenAiChat => build_openai_chat(req),
        ChatProtocol::OpenAiResponses => build_openai_responses(req),
        ChatProtocol::Anthropic => build_anthropic(req),
    };
    payload.to_string()
}

fn build_openai_chat(req: &ChatRequest) -> Value {
    let mut messages = Vec::new();
    if let Some(sys) = &req.system {
        messages.push(json!({"role": "system", "content": sys}));
    }
    messages.push(json!({"role": "user", "content": req.prompt}));

    let mut obj = Map::new();
    obj.insert("model".into(), json!(req.model));
    obj.insert("messages".into(), Value::Array(messages));
    obj.insert("stream".into(), json!(req.stream));
    if req.stream {
        obj.insert("stream_options".into(), json!({"include_usage": true}));
    }
    if let Some(temp) = req.temperature {
        obj.insert("temperature".into(), json!(temp));
    }
    if let Some(max) = req.max_tokens {
        obj.insert("max_tokens".into(), json!(max));
    }
    Value::Object(obj)
}

fn build_openai_responses(req: &ChatRequest) -> Value {
    let mut obj = Map::new();
    obj.insert("model".into(), json!(req.model));
    obj.insert("input".into(), json!(req.prompt));
    obj.insert("stream".into(), json!(req.stream));
    if let Some(sys) = &req.system {
        obj.insert("instructions".into(), json!(sys));
    }
    if let Some(temp) = req.temperature {
        obj.insert("temperature".into(), json!(temp));
    }
    if let Some(max) = req.max_tokens {
        obj.insert("max_output_tokens".into(), json!(max));
    }
    Value::Object(obj)
}

fn build_anthropic(req: &ChatRequest) -> Value {
    let mut obj = Map::new();
    obj.insert("model".into(), json!(req.model));
    obj.insert("max_tokens".into(), json!(req.max_tokens.unwrap_or(DEFAULT_ANTHROPIC_MAX_TOKENS)));
    obj.insert("messages".into(), json!([{"role": "user", "content": req.prompt}]));
    obj.insert("stream".into(), json!(req.stream));
    if let Some(sys) = &req.system {
        obj.insert("system".into(), json!(sys));
    }
    if let Some(temp) = req.temperature {
        obj.insert("temperature".into(), json!(temp));
    }
    Value::Object(obj)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_req(stream: bool) -> ChatRequest {
        ChatRequest {
            model: "test-model".into(),
            prompt: "hello".into(),
            system: Some("be brief".into()),
            temperature: Some(0.5),
            max_tokens: None,
            stream,
        }
    }

    #[test]
    fn builds_openai_chat_request() {
        let v: Value = serde_json::from_str(&build_chat_body(ChatProtocol::OpenAiChat, &sample_req(true))).unwrap();
        assert_eq!(v["model"], "test-model");
        assert_eq!(v["stream"], true);
        assert_eq!(v["stream_options"]["include_usage"], true);
        assert_eq!(v["messages"][0]["role"], "system");
        assert_eq!(v["messages"][1]["content"], "hello");
    }

    #[test]
    fn builds_openai_responses_request() {
        let mut req = sample_req(false);
        req.max_tokens = Some(256);
        let v: Value = serde_json::from_str(&build_chat_body(ChatProtocol::OpenAiResponses, &req)).unwrap();
        assert_eq!(v["input"], "hello");
        assert_eq!(v["instructions"], "be brief");
        assert_eq!(v["max_output_tokens"], 256);
        assert_eq!(v["stream"], false);
    }

    #[test]
    fn builds_anthropic_request_with_default_max_tokens() {
        let v: Value = serde_json::from_str(&build_chat_body(ChatProtocol::Anthropic, &sample_req(true))).unwrap();
        assert_eq!(v["max_tokens"], DEFAULT_ANTHROPIC_MAX_TOKENS);
        assert_eq!(v["system"], "be brief");
        assert_eq!(v["messages"][0]["content"], "hello");
    }
}
