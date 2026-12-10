//! OpenAI wire-format compilers for Chat Completions, Responses, and Decisions.

use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::config::{ConfigError, EXIT_RUNTIME, EXIT_USAGE};
use crate::providers::{ChatRequest, CompiledRequest, RequestOverrides, json_schema_format, u32_field};

/// Default model used by `ldecide -p openai` when `-m`/`LDECIDE_MODEL` is unset.
pub const DEFAULT_DECISION_MODEL: &str = "gpt-6-luna";

/// Build an OpenAI `POST /v1/decisions` JSON payload from CLI questions and/or a questions file.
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

/// Pass through an Open Responses document for `POST /v1/responses` with CLI overrides applied.
pub fn compile_responses(src: &Map<String, Value>, model: &str, ov: &RequestOverrides) -> CompiledRequest {
    let mut out = src.clone();
    out.insert("model".into(), json!(model));
    out.insert("stream".into(), json!(ov.stream));
    if let Some(sys) = &ov.system { out.insert("instructions".into(), json!(sys)); }
    if let Some(t) = ov.temperature { out.insert("temperature".into(), json!(t)); }
    if let Some(m) = ov.max_tokens { out.insert("max_output_tokens".into(), json!(m)); }
    if let Some(e) = ov.reasoning_effort { out.insert("reasoning".into(), json!({"effort": e.as_str()})); }
    CompiledRequest { body: Value::Object(out).to_string(), extra_headers: Vec::new() }
}

/// Build a single-turn `POST /v1/chat/completions` JSON object from a [`ChatRequest`].
pub fn build_chat(req: &ChatRequest) -> Value {
    let mut messages = Vec::new();
    if let Some(sys) = &req.system {
        messages.push(json!({"role": "system", "content": sys}));
    }
    messages.push(json!({"role": "user", "content": req.prompt}));
    let mut obj = Map::new();
    obj.insert("model".into(), json!(req.model));
    obj.insert("messages".into(), Value::Array(messages));
    obj.insert("stream".into(), json!(req.stream));
    if req.stream { obj.insert("stream_options".into(), json!({"include_usage": true})); }
    if let Some(temp) = req.temperature { obj.insert("temperature".into(), json!(temp)); }
    if let Some(max) = req.max_tokens { obj.insert("max_tokens".into(), json!(max)); }
    if let Some(e) = req.reasoning_effort { obj.insert("reasoning_effort".into(), json!(e.as_str())); }
    Value::Object(obj)
}

/// Build a single-turn `POST /v1/responses` JSON object from a [`ChatRequest`].
pub fn build_responses(req: &ChatRequest) -> Value {
    let mut obj = Map::new();
    obj.insert("model".into(), json!(req.model));
    obj.insert("input".into(), json!(req.prompt));
    obj.insert("stream".into(), json!(req.stream));
    if let Some(sys) = &req.system { obj.insert("instructions".into(), json!(sys)); }
    if let Some(temp) = req.temperature { obj.insert("temperature".into(), json!(temp)); }
    if let Some(max) = req.max_tokens { obj.insert("max_output_tokens".into(), json!(max)); }
    if let Some(e) = req.reasoning_effort { obj.insert("reasoning".into(), json!({"effort": e.as_str()})); }
    Value::Object(obj)
}

/// Translate an Open Responses document into an OpenAI `POST /v1/chat/completions` payload.
pub fn compile_chat(
    src: &Map<String, Value>,
    model: &str,
    ov: &RequestOverrides,
) -> Result<CompiledRequest, ConfigError> {
    let mut messages = Vec::new();
    let system = ov.system.as_deref().or_else(|| src.get("instructions").and_then(Value::as_str));
    if let Some(sys) = system {
        messages.push(json!({"role": "system", "content": sys}));
    }
    messages.extend(input_to_messages(src.get("input"))?);
    let mut out = Map::new();
    out.insert("model".into(), json!(model));
    out.insert("messages".into(), Value::Array(messages));
    out.insert("stream".into(), json!(ov.stream));
    if ov.stream { out.insert("stream_options".into(), json!({"include_usage": true})); }
    if let Some(t) = ov.temperature.or_else(|| src.get("temperature").and_then(Value::as_f64)) {
        out.insert("temperature".into(), json!(t));
    }
    if let Some(m) = ov.max_tokens.or_else(|| u32_field(src, "max_output_tokens")) {
        out.insert("max_tokens".into(), json!(m));
    }
    if let Some(effort) = ov
        .reasoning_effort
        .map(super::ReasoningEffort::as_str)
        .or_else(|| src.get("reasoning").and_then(|r| r.get("effort")).and_then(Value::as_str))
    {
        out.insert("reasoning_effort".into(), json!(effort));
    }
    if let Some(fmt) = json_schema_format(src) {
        out.insert("response_format".into(), json!({
            "type": "json_schema",
            "json_schema": {
                "name": fmt.get("name").cloned().unwrap_or_else(|| json!("response")),
                "strict": fmt.get("strict").cloned().unwrap_or(Value::Bool(true)),
                "schema": fmt.get("schema").cloned().unwrap_or_else(|| json!({})),
            }
        }));
    }
    if let Some(tools) = src.get("tools").and_then(Value::as_array) {
        let compiled = compile_tools(tools);
        if !compiled.is_empty() {
            out.insert("tools".into(), Value::Array(compiled));
        }
    }
    if let Some(tc) = src.get("tool_choice") {
        out.insert("tool_choice".into(), tc.clone());
    }
    Ok(CompiledRequest { body: Value::Object(out).to_string(), extra_headers: Vec::new() })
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

fn compile_tools(tools: &[Value]) -> Vec<Value> {
    tools.iter().filter(|t| t.get("type").and_then(Value::as_str) == Some("function")).map(|t| {
        let mut f = Map::new();
        for k in ["name", "description", "parameters", "strict"] {
            if let Some(v) = t.get(k) { f.insert(k.into(), v.clone()); }
        }
        json!({ "type": "function", "function": Value::Object(f) })
    }).collect()
}
