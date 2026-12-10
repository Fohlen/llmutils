use std::path::Path;

use serde_json::{Map, Value, json};

use crate::config::ConfigError;
use crate::providers::{CompiledRequest, RequestOverrides, json_schema_format, openai, u32_field};
use crate::tools::compile_openai_chat_tools;

const REQUEST_KEYS: &[&str] = &["input", "instructions", "text", "tools", "model", "reasoning"];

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
    obj.insert("input".into(), Value::String(stdin_text.to_owned()));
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

pub(crate) fn compile_openai_chat(
    src: &Map<String, Value>,
    model: &str,
    ov: &RequestOverrides,
) -> Result<CompiledRequest, ConfigError> {
    let mut messages = Vec::new();
    let system = ov.system.as_deref().or_else(|| src.get("instructions").and_then(Value::as_str));
    if let Some(sys) = system {
        messages.push(json!({"role": "system", "content": sys}));
    }
    messages.extend(openai::input_to_messages(src.get("input"))?);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_plain_text_and_preserves_existing_request() {
        let wrapped = parse_or_wrap_input("Alice is 30\n");
        assert_eq!(wrapped.get("input"), Some(&json!("Alice is 30\n")));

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
