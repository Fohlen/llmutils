//! Provider wire-format compilers and protocol dispatchers.
//!
//! Input builders (`lmsg`, `lattach`, `lschema`, `ltools`) construct a single
//! provider-agnostic Open Responses document via [`openresponses`]. At send time,
//! [`compile_request`] translates that document for the target [`ChatProtocol`]:
//! - [`ChatProtocol::OpenAiResponses`] → [`openai::compile_responses`] (1:1 passthrough)
//! - [`ChatProtocol::OpenAiChat`] → [`openai::compile_chat`] (`/v1/chat/completions`)
//! - [`ChatProtocol::Anthropic`] → [`anthropic::compile_request`] (`/v1/messages`)
//!
//! Decision requests (`ldecide`) dispatch via [`build_decision_body`] to
//! [`openai::build_decisions`] or [`jev::build_decisions`].

pub mod anthropic;
pub mod gemini;
pub mod jev;
pub mod openai;
pub mod openresponses;
pub mod request;

pub use request::{ChatProtocol, ChatRequest, ReasoningEffort, build_chat_body};

use std::path::Path;

use serde_json::{Map, Value};

use crate::config::{ConfigError, EXIT_USAGE};

/// Serialized provider request body and any protocol-specific HTTP headers
/// (for example `anthropic-beta` when structured outputs are attached).
pub struct CompiledRequest {
    /// JSON request payload ready to POST to the provider endpoint.
    pub body: String,
    /// Additional HTTP headers required by the compiled payload.
    pub extra_headers: Vec<(&'static str, String)>,
}

/// CLI flag overrides applied on top of an Open Responses JSON document.
pub struct RequestOverrides {
    /// Model ID override (`-m` / `LLMUTILS_MODEL`).
    pub model: Option<String>,
    /// System prompt override (`-s` / `--system-file` / `LLMUTILS_SYSTEM`).
    pub system: Option<String>,
    /// Sampling temperature override (`-t`).
    pub temperature: Option<f64>,
    /// Max output tokens override (`--max-tokens`).
    pub max_tokens: Option<u32>,
    /// Reasoning effort override (`--reasoning-effort`).
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Whether to request SSE streaming (`true` unless `--no-stream`).
    pub stream: bool,
}

/// Parse an Open Responses JSON object and compile it for `protocol`.
///
/// # Errors
///
/// Returns a [`ConfigError`] with [`EXIT_USAGE`] if `raw_json` is not a JSON
/// object, lacks a model (both in `ov` and in the document), or contains
/// unsupported input items/attachments for the target protocol.
pub fn compile_request(
    protocol: ChatProtocol,
    raw_json: &str,
    ov: &RequestOverrides,
) -> Result<CompiledRequest, ConfigError> {
    let parsed: Value = serde_json::from_str(raw_json)
        .map_err(|e| ConfigError::usage(format!("invalid --request JSON: {e}")))?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| ConfigError::usage("--request input must be a JSON object"))?;
    let model = ov
        .model
        .clone()
        .or_else(|| obj.get("model").and_then(Value::as_str).map(str::to_owned))
        .ok_or_else(|| ConfigError::usage("missing model: pass -m/--model, LLMUTILS_MODEL, or set 'model' in request"))?;
    match protocol {
        ChatProtocol::OpenAiResponses => Ok(openai::compile_responses(obj, &model, ov)),
        ChatProtocol::OpenAiChat => openai::compile_chat(obj, &model, ov),
        ChatProtocol::Anthropic => anthropic::compile_request(obj, &model, ov),
        ChatProtocol::Gemini => gemini::compile_request(obj, ov),
    }
}

pub(crate) fn json_schema_format(src: &Map<String, Value>) -> Option<&Map<String, Value>> {
    let fmt = src.get("text")?.get("format")?.as_object()?;
    (fmt.get("type").and_then(Value::as_str) == Some("json_schema")).then_some(fmt)
}

pub(crate) fn u32_field(src: &Map<String, Value>, key: &str) -> Option<u32> {
    src.get(key)?.as_u64().and_then(|v| u32::try_from(v).ok())
}

/// Build a `/decisions` JSON request body for `proto` (`"openai"` or `"jev"`).
///
/// # Errors
///
/// Returns `(EXIT_USAGE, msg)` for unknown providers, missing questions, or
/// malformed `--questions` JSON, and `(EXIT_RUNTIME, msg)` on file read errors.
pub fn build_decision_body(
    proto: &str,
    model: &str,
    input: &str,
    cli_questions: &[Value],
    file: Option<&Path>,
) -> Result<String, (u8, String)> {
    match proto {
        "openai" => openai::build_decisions(model, input, cli_questions, file),
        "jev" => jev::build_decisions(model, input, cli_questions, file),
        other => Err((EXIT_USAGE, format!("unsupported provider '{other}' (expected 'openai' or 'jev')"))),
    }
}
