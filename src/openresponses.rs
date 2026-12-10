use std::path::Path;

use serde_json::{Map, Value, json};

use crate::config::ConfigError;
use crate::request::ChatProtocol;
use crate::tools::{compile_anthropic_tools, compile_openai_chat_tools};

const DEFAULT_ANTHROPIC_MAX_TOKENS: u32 = 4096;
const ANTHROPIC_STRUCTURED_BETA: &str = "structured-outputs-2025-11-13";
const REQUEST_KEYS: &[&str] = &["input", "instructions", "text", "tools", "model", "reasoning"];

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

pub fn parse_existing_request(stdin_text: &str) -> Option<Map<String, Value>> {
    let trimmed = stdin_text.trim();
    if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed)
        && REQUEST_KEYS.iter().any(|k| obj.contains_key(*k))
    {
        return Some(obj);
    }
    None
}

pub fn parse_or_wrap_input(stdin_text: &str) -> Map<String, Value> {
    if stdin_text.trim().is_empty() {
        return Map::new();
    }
    if let Some(obj) = parse_existing_request(stdin_text) {
        return obj;
    }
    let mut obj = Map::new();
    obj.insert("input".into(), Value::String(stdin_text.trim_end().to_owned()));
    obj
}

pub fn append_message(req: &mut Map<String, Value>, role: &str, text: &str) -> Result<(), String> {
    let normalized = role.trim().to_ascii_lowercase();
    if normalized == "system" {
        let updated = match req.get("instructions").and_then(Value::as_str) {
            Some(prev) if !prev.is_empty() => format!("{prev}\n\n{text}"),
            _ => text.to_owned(),
        };
        req.insert("instructions".into(), Value::String(updated));
        return Ok(());
    }
    let content_type = match normalized.as_str() {
        "user" | "developer" => "input_text",
        "assistant" => "output_text",
        other => {
            return Err(format!(
                "unsupported role '{other}' (expected user, assistant, system, or developer)"
            ));
        }
    };
    let items = ensure_input_array(req)?;
    items.push(json!({
        "type": "message",
        "role": normalized,
        "content": [{ "type": content_type, "text": text }],
    }));
    Ok(())
}

fn ensure_input_array(req: &mut Map<String, Value>) -> Result<&mut Vec<Value>, String> {
    if let Some(Value::String(prev)) = req.get("input").cloned() {
        req.insert(
            "input".into(),
            json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": prev}]}]),
        );
    }
    let entry = req.entry("input").or_insert_with(|| Value::Array(Vec::new()));
    entry
        .as_array_mut()
        .ok_or_else(|| "existing 'input' field is not a string or array".to_owned())
}

pub fn attach_json_schema(
    req: &mut Map<String, Value>,
    name: &str,
    strict: bool,
    schema: Value,
) -> Result<(), String> {
    validate_schema_name(name)?;
    if !schema.is_object() {
        return Err("schema must be a JSON object".to_owned());
    }
    let format = json!({
        "type": "json_schema",
        "name": name,
        "strict": strict,
        "schema": schema,
    });
    let text_entry = req.entry("text").or_insert_with(|| Value::Object(Map::new()));
    let text_obj = text_entry
        .as_object_mut()
        .ok_or_else(|| "existing 'text' field is not a JSON object".to_owned())?;
    text_obj.insert("format".into(), format);
    Ok(())
}

pub fn derive_schema_name(path: &Path, schema: &Value) -> String {
    let raw = schema
        .get("title")
        .and_then(Value::as_str)
        .or_else(|| path.file_stem().and_then(|s| s.to_str()))
        .unwrap_or("response");
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .take(64)
        .collect();
    if cleaned.is_empty() { "response".to_owned() } else { cleaned }
}

fn validate_schema_name(name: &str) -> Result<(), String> {
    let valid = !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if valid {
        Ok(())
    } else {
        Err(format!("invalid schema name '{name}' (must be 1..=64 chars of [a-zA-Z0-9_-])"))
    }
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
        ChatProtocol::OpenAiResponses => Ok(compile_responses(obj, &model, ov)),
        ChatProtocol::OpenAiChat => compile_openai_chat(obj, &model, ov),
        ChatProtocol::Anthropic => compile_anthropic(obj, &model, ov),
    }
}

fn compile_responses(src: &Map<String, Value>, model: &str, ov: &RequestOverrides) -> CompiledRequest {
    let mut out = src.clone();
    out.insert("model".into(), json!(model));
    out.insert("stream".into(), json!(ov.stream));
    if let Some(sys) = &ov.system { out.insert("instructions".into(), json!(sys)); }
    if let Some(t) = ov.temperature { out.insert("temperature".into(), json!(t)); }
    if let Some(m) = ov.max_tokens { out.insert("max_output_tokens".into(), json!(m)); }
    CompiledRequest { body: Value::Object(out).to_string(), extra_headers: Vec::new() }
}

fn compile_openai_chat(
    src: &Map<String, Value>,
    model: &str,
    ov: &RequestOverrides,
) -> Result<CompiledRequest, ConfigError> {
    let mut messages = Vec::new();
    let system = ov.system.as_deref().or_else(|| src.get("instructions").and_then(Value::as_str));
    if let Some(sys) = system {
        messages.push(json!({"role": "system", "content": sys}));
    }
    messages.extend(input_to_messages(src.get("input"), ChatProtocol::OpenAiChat)?);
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
    if let Some(effort) = src.get("reasoning").and_then(|r| r.get("effort")).and_then(Value::as_str) {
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
        let compiled = compile_openai_chat_tools(tools);
        if !compiled.is_empty() {
            out.insert("tools".into(), Value::Array(compiled));
        }
    }
    if let Some(tc) = src.get("tool_choice") {
        out.insert("tool_choice".into(), tc.clone());
    }
    Ok(CompiledRequest { body: Value::Object(out).to_string(), extra_headers: Vec::new() })
}

fn compile_anthropic(
    src: &Map<String, Value>,
    model: &str,
    ov: &RequestOverrides,
) -> Result<CompiledRequest, ConfigError> {
    let messages = input_to_messages(src.get("input"), ChatProtocol::Anthropic)?;
    let max_tokens = ov.max_tokens.or_else(|| u32_field(src, "max_output_tokens")).unwrap_or(DEFAULT_ANTHROPIC_MAX_TOKENS);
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
        let compiled = compile_anthropic_tools(tools);
        if !compiled.is_empty() {
            out.insert("tools".into(), Value::Array(compiled));
        }
    }
    Ok(CompiledRequest { body: Value::Object(out).to_string(), extra_headers })
}

fn input_to_messages(input: Option<&Value>, protocol: ChatProtocol) -> Result<Vec<Value>, ConfigError> {
    match input {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(vec![json!({"role": "user", "content": s})]),
        Some(Value::Array(items)) if !items.is_empty() => {
            items.iter().map(|it| item_to_message(it, protocol)).collect()
        }
        _ => Err(ConfigError::usage("--request JSON must contain a non-empty 'input'")),
    }
}

fn item_to_message(item: &Value, protocol: ChatProtocol) -> Result<Value, ConfigError> {
    match item.get("type").and_then(Value::as_str) {
        Some("function_call") => return function_call_to_message(item, protocol),
        Some("function_call_output") => return function_output_to_message(item, protocol),
        _ => {}
    }
    let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
    match item.get("content") {
        Some(Value::String(s)) => Ok(json!({"role": role, "content": s})),
        Some(Value::Array(parts)) => {
            if parts.len() == 1
                && let Some(text) = parts[0].get("text").and_then(Value::as_str)
            {
                return Ok(json!({"role": role, "content": text}));
            }
            let wire_parts: Result<Vec<Value>, ConfigError> =
                parts.iter().map(|p| part_to_wire(p, protocol)).collect();
            Ok(json!({"role": role, "content": wire_parts?}))
        }
        _ => Err(ConfigError::usage("unsupported input item in --request JSON")),
    }
}

fn function_call_to_message(item: &Value, protocol: ChatProtocol) -> Result<Value, ConfigError> {
    let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
    let args = item.get("arguments").and_then(Value::as_str).unwrap_or("{}");
    if protocol == ChatProtocol::Anthropic {
        let input: Value = serde_json::from_str(args).unwrap_or_else(|_| json!({}));
        return Ok(json!({ "role": "assistant", "content": [{ "type": "tool_use", "id": call_id, "name": name, "input": input }] }));
    }
    Ok(json!({
        "role": "assistant",
        "content": Value::Null,
        "tool_calls": [{ "id": call_id, "type": "function", "function": { "name": name, "arguments": args } }],
    }))
}

fn function_output_to_message(item: &Value, protocol: ChatProtocol) -> Result<Value, ConfigError> {
    let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
    let output = item.get("output").and_then(Value::as_str).unwrap_or("");
    if protocol == ChatProtocol::Anthropic {
        return Ok(json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": call_id, "content": output }] }));
    }
    Ok(json!({ "role": "tool", "tool_call_id": call_id, "content": output }))
}

fn part_to_wire(part: &Value, protocol: ChatProtocol) -> Result<Value, ConfigError> {
    match part.get("type").and_then(Value::as_str) {
        Some("input_text" | "output_text" | "text") => {
            let text = part.get("text").and_then(Value::as_str).unwrap_or("");
            Ok(json!({ "type": "text", "text": text }))
        }
        Some("input_image") => image_part_to_wire(part, protocol),
        Some("input_file") => file_part_to_wire(part, protocol),
        other => Err(ConfigError::usage(format!("unsupported content part type '{other:?}'"))),
    }
}

fn image_part_to_wire(part: &Value, protocol: ChatProtocol) -> Result<Value, ConfigError> {
    let url = part
        .get("image_url")
        .and_then(Value::as_str)
        .ok_or_else(|| ConfigError::usage("input_image missing 'image_url'"))?;
    if protocol == ChatProtocol::Anthropic {
        let (mime, data) = parse_data_url(url)?;
        return Ok(json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } }));
    }
    Ok(json!({ "type": "image_url", "image_url": { "url": url } }))
}

fn file_part_to_wire(part: &Value, protocol: ChatProtocol) -> Result<Value, ConfigError> {
    let file_data = part
        .get("file_data")
        .and_then(Value::as_str)
        .ok_or_else(|| ConfigError::usage("input_file missing 'file_data'"))?;
    let filename = part.get("filename").and_then(Value::as_str).unwrap_or("document.pdf");
    if protocol == ChatProtocol::Anthropic {
        let (mime, data) = parse_data_url(file_data)?;
        return Ok(json!({ "type": "document", "source": { "type": "base64", "media_type": mime, "data": data } }));
    }
    Ok(json!({ "type": "file", "file": { "filename": filename, "file_data": file_data } }))
}

fn parse_data_url(url: &str) -> Result<(&str, &str), ConfigError> {
    let rest = url
        .strip_prefix("data:")
        .ok_or_else(|| ConfigError::usage("Anthropic attachments require base64 data: URLs"))?;
    let (mime, data) = rest
        .split_once(";base64,")
        .ok_or_else(|| ConfigError::usage("expected ';base64,' in data URL"))?;
    Ok((mime, data))
}

fn json_schema_format(src: &Map<String, Value>) -> Option<&Map<String, Value>> {
    let fmt = src.get("text")?.get("format")?.as_object()?;
    (fmt.get("type").and_then(Value::as_str) == Some("json_schema")).then_some(fmt)
}

fn u32_field(src: &Map<String, Value>, key: &str) -> Option<u32> {
    src.get(key)?.as_u64().and_then(|v| u32::try_from(v).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_plain_text_and_preserves_existing_request() {
        let wrapped = parse_or_wrap_input("Alice is 30\n");
        assert_eq!(wrapped.get("input"), Some(&json!("Alice is 30")));

        let existing = parse_or_wrap_input(r#"{"instructions":"be brief","input":"hi"}"#);
        assert_eq!(existing.get("instructions"), Some(&json!("be brief")));
        assert_eq!(existing.get("input"), Some(&json!("hi")));
    }

    #[test]
    fn attaches_json_schema_per_openresponses_spec() {
        let mut req = parse_or_wrap_input("Alice is 30");
        attach_json_schema(&mut req, "person", true, json!({"type": "object"})).unwrap();
        assert_eq!(req["text"]["format"]["type"], "json_schema");
        assert_eq!(req["text"]["format"]["name"], "person");
        assert_eq!(req["text"]["format"]["strict"], true);
    }
}
