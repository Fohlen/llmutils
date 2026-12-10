use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::config::{ConfigError, EXIT_RUNTIME, EXIT_USAGE};
use crate::providers::{CompiledRequest, RequestOverrides};

pub const DEFAULT_DECISION_MODEL: &str = "gpt-6-luna";

pub fn build_decisions(
    model: &str,
    input: &str,
    cli_questions: &[Value],
    file: Option<&Path>,
) -> Result<String, (u8, String)> {
    let mut qs = cli_questions.to_vec();
    if let Some(p) = file {
        let raw = fs::read_to_string(p)
            .map_err(|e| (EXIT_RUNTIME, format!("failed reading '{}': {e}", p.display())))?;
        let val: Value = serde_json::from_str(&raw)
            .map_err(|e| (EXIT_USAGE, format!("invalid JSON in '{}': {e}", p.display())))?;
        let arr = val
            .as_array()
            .ok_or_else(|| (EXIT_USAGE, "--questions must be a JSON array for openai".to_owned()))?;
        qs.extend(arr.iter().cloned());
    }
    if qs.is_empty() {
        return Err((
            EXIT_USAGE,
            "missing questions: pass --predicate, --choice, --score, or --questions".to_owned(),
        ));
    }
    Ok(json!({ "model": model, "input": input, "questions": qs }).to_string())
}

pub fn compile_responses(src: &Map<String, Value>, model: &str, ov: &RequestOverrides) -> CompiledRequest {
    let mut out = src.clone();
    out.insert("model".into(), json!(model));
    out.insert("stream".into(), json!(ov.stream));
    if let Some(sys) = &ov.system { out.insert("instructions".into(), json!(sys)); }
    if let Some(t) = ov.temperature { out.insert("temperature".into(), json!(t)); }
    if let Some(m) = ov.max_tokens { out.insert("max_output_tokens".into(), json!(m)); }
    CompiledRequest { body: Value::Object(out).to_string(), extra_headers: Vec::new() }
}

pub(crate) fn input_to_messages(input: Option<&Value>) -> Result<Vec<Value>, ConfigError> {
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
    json!({
        "role": "assistant",
        "content": Value::Null,
        "tool_calls": [{ "id": call_id, "type": "function", "function": { "name": name, "arguments": args } }],
    })
}

fn function_output_to_message(item: &Value) -> Value {
    let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
    let output = item.get("output").and_then(Value::as_str).unwrap_or("");
    json!({ "role": "tool", "tool_call_id": call_id, "content": output })
}

fn part_to_wire(part: &Value) -> Result<Value, ConfigError> {
    match part.get("type").and_then(Value::as_str) {
        Some("input_text" | "output_text" | "text") => {
            Ok(json!({ "type": "text", "text": part.get("text").and_then(Value::as_str).unwrap_or("") }))
        }
        Some("input_image") => {
            let url = part.get("image_url").and_then(Value::as_str).ok_or_else(|| ConfigError::usage("input_image missing 'image_url'"))?;
            Ok(json!({ "type": "image_url", "image_url": { "url": url } }))
        }
        Some("input_file") => {
            let file_data = part.get("file_data").and_then(Value::as_str).ok_or_else(|| ConfigError::usage("input_file missing 'file_data'"))?;
            let filename = part.get("filename").and_then(Value::as_str).unwrap_or("document.pdf");
            Ok(json!({ "type": "file", "file": { "filename": filename, "file_data": file_data } }))
        }
        other => Err(ConfigError::usage(format!("unsupported content part type '{other:?}'"))),
    }
}
