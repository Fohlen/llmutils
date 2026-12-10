//! Canonical Open Responses JSON document builder.
//!
//! Used by `lmsg`, `lschema`, `ltools`, and `lattach` to compose provider-agnostic
//! request objects following the Open Responses specification (`vendor/openresponses`).
//! Plain text piped on stdin is wrapped verbatim without stripping trailing whitespace.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::config::ExitError;

const REQUEST_KEYS: &[&str] = &["input", "instructions", "text", "tools", "model", "reasoning"];

/// Return `Some(map)` if `stdin_text` is a JSON object containing at least one
/// recognized Open Responses top-level field.
pub fn parse_existing_request(stdin_text: &str) -> Option<Map<String, Value>> {
    let trimmed = stdin_text.trim();
    if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed)
        && REQUEST_KEYS.iter().any(|k| obj.contains_key(*k))
    {
        return Some(obj);
    }
    None
}

/// Parse an existing Open Responses JSON object or wrap plain text verbatim as `{"input": ...}`.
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

/// Append a message item (or merge into `instructions` for `role == "system"`).
///
/// # Errors
///
/// Returns an error message if `role` is not one of `user`, `assistant`, `system`,
/// or `developer`, or if an existing `input` field is neither a string nor an array.
pub fn append_message(req: &mut Map<String, Value>, role: &str, text: &str) -> Result<(), ExitError> {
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
            return Err(ExitError::usage(format!(
                "unsupported role '{other}' (expected user, assistant, system, or developer)"
            )));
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

fn ensure_input_array(req: &mut Map<String, Value>) -> Result<&mut Vec<Value>, ExitError> {
    if let Some(Value::String(prev)) = req.get("input").cloned() {
        req.insert(
            "input".into(),
            json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": prev}]}]),
        );
    }
    let entry = req.entry("input").or_insert_with(|| Value::Array(Vec::new()));
    entry
        .as_array_mut()
        .ok_or_else(|| ExitError::usage("existing 'input' field is not a string or array"))
}

/// Attach a `text.format` JSON Schema constraint to an Open Responses request object.
///
/// # Errors
///
/// Returns an error if `name` is invalid (must be 1..=64 `[a-zA-Z0-9_-]` chars)
/// or if `schema` is not a JSON object.
pub fn attach_json_schema(
    req: &mut Map<String, Value>,
    name: &str,
    strict: bool,
    schema: Value,
) -> Result<(), ExitError> {
    validate_schema_name(name)?;
    if !schema.is_object() {
        return Err(ExitError::usage("schema must be a JSON object"));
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
        .ok_or_else(|| ExitError::usage("existing 'text' field is not a JSON object"))?;
    text_obj.insert("format".into(), format);
    Ok(())
}

/// Derive a valid Open Responses schema name from a schema's `title` field or file stem.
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

fn validate_schema_name(name: &str) -> Result<(), ExitError> {
    let valid = !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if valid {
        Ok(())
    } else {
        Err(ExitError::usage(format!("invalid schema name '{name}' (must be 1..=64 chars of [a-zA-Z0-9_-])")))
    }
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
