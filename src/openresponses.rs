use std::path::Path;

use serde_json::{Map, Value, json};

const REQUEST_KEYS: &[&str] = &["input", "instructions", "text", "tools", "model", "reasoning"];

pub fn parse_or_wrap_input(stdin_text: &str) -> Map<String, Value> {
    let trimmed = stdin_text.trim();
    if trimmed.is_empty() {
        return Map::new();
    }
    if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(trimmed)
        && REQUEST_KEYS.iter().any(|k| obj.contains_key(*k))
    {
        return obj;
    }
    let mut obj = Map::new();
    obj.insert("input".into(), Value::String(stdin_text.trim_end().to_owned()));
    obj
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
