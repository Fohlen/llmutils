//! `/models` JSON response parser for `lmodels`.

use serde_json::Value;

/// Extract raw model IDs from an OpenAI- or Anthropic-compatible `{"data": [{"id": ...}]}` payload.
pub fn extract_model_ids(body: &str) -> Result<Vec<String>, String> {
    let parsed: Value =
        serde_json::from_str(body).map_err(|err| format!("invalid JSON in /models response: {err}"))?;
    let data = parsed
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing 'data' array in /models response".to_owned())?;
    let mut ids = Vec::with_capacity(data.len());
    for item in data {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            ids.push(id.to_owned());
        }
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_openai_and_anthropic_model_ids() {
        let openai = r#"{"object":"list","data":[{"id":"gpt-4o"},{"id":"gpt-4o-mini"}]}"#;
        assert_eq!(extract_model_ids(openai).unwrap(), vec!["gpt-4o", "gpt-4o-mini"]);

        let anthropic = r#"{"data":[{"type":"model","id":"claude-sonnet-4-5","max_tokens":8192}],"has_more":false}"#;
        assert_eq!(extract_model_ids(anthropic).unwrap(), vec!["claude-sonnet-4-5"]);
    }

    #[test]
    fn rejects_invalid_models_payload() {
        assert!(extract_model_ids("not json").is_err());
        assert!(extract_model_ids(r#"{"models":[]}"#).is_err());
    }
}
