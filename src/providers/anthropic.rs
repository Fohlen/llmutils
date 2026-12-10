//! Anthropic Messages wire-format compiler (`POST /v1/messages`).
//!
//! Translates Open Responses documents into Anthropic Messages payloads, including
//! `output_config.format` + `anthropic-beta: structured-outputs-2025-11-13` for JSON
//! Schemas, `tool_use`/`tool_result` blocks, and base64 `image`/`document` sources.

use serde_json::{Map, Value, json};

use crate::config::ConfigError;
use crate::providers::{ChatRequest, CompiledRequest, ReasoningEffort, RequestOverrides, json_schema_format, u32_field};

/// Default `max_tokens` required by Anthropic Messages when not explicitly specified.
pub const DEFAULT_MAX_TOKENS: u32 = 4096;
const ANTHROPIC_STRUCTURED_BETA: &str = "structured-outputs-2025-11-13";

/// Build a single-turn Anthropic `POST /v1/messages` JSON object from a [`ChatRequest`].
pub fn build_chat(req: &ChatRequest) -> Value {
    let mut obj = Map::new();
    let max_tokens = req.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS);
    obj.insert("model".into(), json!(req.model));
    obj.insert("max_tokens".into(), json!(max_tokens));
    obj.insert("messages".into(), json!([{"role": "user", "content": req.prompt}]));
    obj.insert("stream".into(), json!(req.stream));
    if let Some(sys) = &req.system { obj.insert("system".into(), json!(sys)); }
    if let Some(temp) = req.temperature { obj.insert("temperature".into(), json!(temp)); }
    if let Some(effort) = req.reasoning_effort {
        apply_thinking(&mut obj, max_tokens, effort);
    }
    Value::Object(obj)
}

/// Translate an Open Responses document into an Anthropic `POST /v1/messages` request.
pub fn compile_request(
    src: &Map<String, Value>,
    model: &str,
    ov: &RequestOverrides,
) -> Result<CompiledRequest, ConfigError> {
    let messages = input_to_messages(src.get("input"))?;
    let max_tokens = ov.max_tokens.or_else(|| u32_field(src, "max_output_tokens")).unwrap_or(DEFAULT_MAX_TOKENS);
    let mut out = Map::new();
    out.insert("model".into(), json!(model));
    out.insert("max_tokens".into(), json!(max_tokens));
    out.insert("messages".into(), Value::Array(messages));
    out.insert("stream".into(), json!(ov.stream));
    if let Some(sys) = ov.system.as_deref().or_else(|| src.get("instructions").and_then(Value::as_str)) {
        out.insert("system".into(), json!(sys));
    }
    if let Some(t) = ov.temperature.or_else(|| src.get("temperature").and_then(Value::as_f64)) {
        out.insert("temperature".into(), json!(t));
    }
    let effort = ov.reasoning_effort.or_else(|| {
        src.get("reasoning")
            .and_then(|r| r.get("effort"))
            .and_then(Value::as_str)
            .and_then(|s| ReasoningEffort::parse(s).ok())
    });
    if let Some(e) = effort {
        apply_thinking(&mut out, max_tokens, e);
    }
    let mut extra_headers = Vec::new();
    if let Some(fmt) = json_schema_format(src) {
        out.insert("output_config".into(), json!({
            "format": {
                "type": "json_schema",
                "schema": fmt.get("schema").cloned().unwrap_or_else(|| json!({})),
            }
        }));
        extra_headers.push(("anthropic-beta", ANTHROPIC_STRUCTURED_BETA.to_owned()));
    }
    if let Some(tools) = src.get("tools").and_then(Value::as_array) {
        let compiled = compile_tools(tools);
        if !compiled.is_empty() {
            out.insert("tools".into(), Value::Array(compiled));
        }
    }
    Ok(CompiledRequest { body: Value::Object(out).to_string(), extra_headers })
}

fn apply_thinking(out: &mut Map<String, Value>, max_tokens: u32, effort: ReasoningEffort) {
    let budget = effort.anthropic_budget_tokens();
    if max_tokens <= budget {
        out.insert("max_tokens".into(), json!(budget + 1024));
    }
    out.insert("thinking".into(), json!({ "type": "enabled", "budget_tokens": budget }));
}

fn input_to_messages(input: Option<&Value>) -> Result<Vec<Value>, ConfigError> {
    match input {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(vec![json!({"role": "user", "content": s})]),
        Some(Value::Array(items)) if !items.is_empty() => items.iter().map(item_to_message).collect(),
        _ => Err(ConfigError::usage("--request JSON must contain a non-empty 'input'")),
    }
}

fn item_to_message(item: &Value) -> Result<Value, ConfigError> {
    match item.get("type").and_then(Value::as_str) {
        Some("function_call") => return Ok(function_call_to_message(item)),
        Some("function_call_output") => return Ok(function_output_to_message(item)),
        _ => {}
    }
    let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
    match item.get("content") {
        Some(Value::String(s)) => Ok(json!({"role": role, "content": s})),
        Some(Value::Array(parts)) => {
            if parts.len() == 1 && let Some(text) = parts[0].get("text").and_then(Value::as_str) {
                return Ok(json!({"role": role, "content": text}));
            }
            let wire_parts: Result<Vec<Value>, ConfigError> = parts.iter().map(part_to_wire).collect();
            Ok(json!({"role": role, "content": wire_parts?}))
        }
        _ => Err(ConfigError::usage("unsupported input item in --request JSON")),
    }
}

fn function_call_to_message(item: &Value) -> Value {
    let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
    let args = item.get("arguments").and_then(Value::as_str).unwrap_or("{}");
    let input: Value = serde_json::from_str(args).unwrap_or_else(|_| json!({}));
    json!({ "role": "assistant", "content": [{ "type": "tool_use", "id": call_id, "name": name, "input": input }] })
}

fn function_output_to_message(item: &Value) -> Value {
    let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
    let output = item.get("output").and_then(Value::as_str).unwrap_or("");
    json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": call_id, "content": output }] })
}

fn part_to_wire(part: &Value) -> Result<Value, ConfigError> {
    match part.get("type").and_then(Value::as_str) {
        Some("input_text" | "output_text" | "text") => {
            Ok(json!({ "type": "text", "text": part.get("text").and_then(Value::as_str).unwrap_or("") }))
        }
        Some("input_image") => {
            let url = part.get("image_url").and_then(Value::as_str).ok_or_else(|| ConfigError::usage("input_image missing 'image_url'"))?;
            let (mime, data) = parse_data_url(url)?;
            Ok(json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } }))
        }
        Some("input_file") => {
            let file_data = part.get("file_data").and_then(Value::as_str).ok_or_else(|| ConfigError::usage("input_file missing 'file_data'"))?;
            let (mime, data) = parse_data_url(file_data)?;
            Ok(json!({ "type": "document", "source": { "type": "base64", "media_type": mime, "data": data } }))
        }
        other => Err(ConfigError::usage(format!("unsupported content part type '{other:?}'"))),
    }
}

fn parse_data_url(url: &str) -> Result<(&str, &str), ConfigError> {
    let rest = url.strip_prefix("data:").ok_or_else(|| ConfigError::usage("Anthropic attachments require base64 data: URLs"))?;
    rest.split_once(";base64,").ok_or_else(|| ConfigError::usage("expected ';base64,' in data URL"))
}

fn compile_tools(tools: &[Value]) -> Vec<Value> {
    tools.iter().filter(|t| t.get("type").and_then(Value::as_str) == Some("function")).map(|t| {
        let mut obj = Map::new();
        if let Some(v) = t.get("name") { obj.insert("name".into(), v.clone()); }
        if let Some(v) = t.get("description") { obj.insert("description".into(), v.clone()); }
        obj.insert("input_schema".into(), t.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}})));
        Value::Object(obj)
    }).collect()
}
