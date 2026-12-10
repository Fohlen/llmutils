//! Chat wire-protocol selection and simple single-turn request construction.

use crate::config::{ConfigError, Provider};
use crate::providers::{anthropic, gemini, openai};

/// Wire protocol used by `lchat` when communicating with an LLM endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatProtocol {
    /// OpenAI Chat Completions (`POST /chat/completions`).
    OpenAiChat,
    /// OpenAI / Open Responses (`POST /responses`).
    OpenAiResponses,
    /// Anthropic Messages (`POST /messages`).
    Anthropic,
    /// Google Gemini (`POST /models/{model}:generateContent`).
    Gemini,
}

impl ChatProtocol {
    /// Parse a CLI or env provider string (`openai-chat`, `openai-responses`, `anthropic`, `gemini`).
    ///
    /// # Errors
    ///
    /// Returns a usage [`ConfigError`] for unrecognized protocol names.
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "openai" | "openai-chat" => Ok(Self::OpenAiChat),
            "responses" | "openai-responses" => Ok(Self::OpenAiResponses),
            "anthropic" => Ok(Self::Anthropic),
            "gemini" => Ok(Self::Gemini),
            other => Err(ConfigError::usage(format!(
                "unsupported provider '{other}' (expected 'openai-chat', 'openai-responses', 'anthropic', or 'gemini')"
            ))),
        }
    }

    /// Map the chat protocol to its auth/base-URL [`Provider`] family.
    pub fn provider(self) -> Provider {
        match self {
            Self::OpenAiChat | Self::OpenAiResponses => Provider::OpenAi,
            Self::Anthropic => Provider::Anthropic,
            Self::Gemini => Provider::Gemini,
        }
    }

    /// Build the full endpoint URL for `base_url`, `model`, and `stream`.
    pub fn endpoint_for(self, base_url: &str, model: &str, stream: bool) -> String {
        match self {
            Self::OpenAiChat => format!("{base_url}/chat/completions"),
            Self::OpenAiResponses => format!("{base_url}/responses"),
            Self::Anthropic => format!("{base_url}/messages"),
            Self::Gemini => {
                let m = model.strip_prefix("models/").unwrap_or(model);
                if stream {
                    format!("{base_url}/models/{m}:streamGenerateContent?alt=sse")
                } else {
                    format!("{base_url}/models/{m}:generateContent")
                }
            }
        }
    }
}

/// Reasoning effort level for thinking-capable models (`--reasoning-effort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasoningEffort {
    /// Minimal reasoning effort.
    Low,
    /// Balanced reasoning effort.
    Medium,
    /// Maximum reasoning effort.
    High,
}

impl ReasoningEffort {
    /// Parse a CLI reasoning effort string (`low`, `medium`, `high`).
    ///
    /// # Errors
    ///
    /// Returns a usage [`ConfigError`] for unrecognized effort levels.
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            other => Err(ConfigError::usage(format!(
                "unsupported reasoning effort '{other}' (expected 'low', 'medium', or 'high')"
            ))),
        }
    }

    /// Return the canonical lowercase wire string (`"low"`, `"medium"`, or `"high"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// Map the effort level to an Anthropic `thinking.budget_tokens` value.
    pub fn anthropic_budget_tokens(self) -> u32 {
        match self {
            Self::Low => 1024,
            Self::Medium => 4096,
            Self::High => 16384,
        }
    }
}

/// Parameters for a simple single-turn `lchat` prompt (without `--request`).
#[derive(Debug, Clone)]
pub struct ChatRequest {
    /// Target model ID.
    pub model: String,
    /// User prompt text.
    pub prompt: String,
    /// Optional system prompt.
    pub system: Option<String>,
    /// Optional sampling temperature.
    pub temperature: Option<f64>,
    /// Optional maximum output tokens.
    pub max_tokens: Option<u32>,
    /// Optional reasoning effort level.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Whether to request SSE streaming.
    pub stream: bool,
}

/// Serialize a single-turn [`ChatRequest`] into the JSON wire body for `protocol`.
pub fn build_chat_body(protocol: ChatProtocol, req: &ChatRequest) -> String {
    let payload = match protocol {
        ChatProtocol::OpenAiChat => openai::build_chat(req),
        ChatProtocol::OpenAiResponses => openai::build_responses(req),
        ChatProtocol::Anthropic => anthropic::build_chat(req),
        ChatProtocol::Gemini => gemini::build_chat(req),
    };
    payload.to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn sample_req(stream: bool) -> ChatRequest {
        ChatRequest {
            model: "test-model".into(),
            prompt: "hello".into(),
            system: Some("be brief".into()),
            temperature: Some(0.5),
            max_tokens: None,
            reasoning_effort: None,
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
        assert_eq!(v["max_tokens"], anthropic::DEFAULT_MAX_TOKENS);
        assert_eq!(v["system"], "be brief");
        assert_eq!(v["messages"][0]["content"], "hello");
    }

    #[test]
    fn builds_reasoning_effort_for_all_protocols() {
        let mut req = sample_req(false);
        req.reasoning_effort = Some(ReasoningEffort::Medium);

        let chat: Value = serde_json::from_str(&build_chat_body(ChatProtocol::OpenAiChat, &req)).unwrap();
        assert_eq!(chat["reasoning_effort"], "medium");

        let resp: Value = serde_json::from_str(&build_chat_body(ChatProtocol::OpenAiResponses, &req)).unwrap();
        assert_eq!(resp["reasoning"]["effort"], "medium");

        let anth: Value = serde_json::from_str(&build_chat_body(ChatProtocol::Anthropic, &req)).unwrap();
        assert_eq!(anth["thinking"]["type"], "enabled");
        assert_eq!(anth["thinking"]["budget_tokens"], 4096);
        assert!(anth["max_tokens"].as_u64().unwrap() > 4096);
    }
}
