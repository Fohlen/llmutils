pub mod anthropic;
pub mod jev;
pub mod openai;
pub mod openresponses;
pub mod request;

pub use request::{ChatProtocol, ChatRequest, build_chat_body};

use std::path::Path;

use serde_json::{Map, Value};

use crate::config::{ConfigError, EXIT_USAGE};

pub struct CompiledRequest {
    pub body: String,
    pub extra_headers: Vec<(&'static str, String)>,
}

pub struct RequestOverrides {
    pub model: Option<String>,
    pub system: Option<String>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    pub stream: bool,
}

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
    }
}

pub(crate) fn json_schema_format(src: &Map<String, Value>) -> Option<&Map<String, Value>> {
    let fmt = src.get("text")?.get("format")?.as_object()?;
    (fmt.get("type").and_then(Value::as_str) == Some("json_schema")).then_some(fmt)
}

pub(crate) fn u32_field(src: &Map<String, Value>, key: &str) -> Option<u32> {
    src.get(key)?.as_u64().and_then(|v| u32::try_from(v).ok())
}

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
