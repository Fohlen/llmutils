//! `/models` JSON response parser for `lmodels`.

use serde_json::Value;

use crate::config::ExitError;

/// Extract raw model IDs from OpenAI/Anthropic (`{"data": [{"id": ...}]}`) or Gemini (`{"models": [{"name": "models/..."}]}`).
pub fn extract_model_ids(body: &str) -> Result<Vec<String>, ExitError> {
    let parsed: Value =
        serde_json::from_str(body).map_err(|err| ExitError::runtime(format!("invalid JSON in /models response: {err}")))?;
    if let Some(data) = parsed.get("data").and_then(Value::as_array) {
        return Ok(data
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect());
    }
    if let Some(models) = parsed.get("models").and_then(Value::as_array) {
        return Ok(models
            .iter()
            .filter_map(|item| item.get("name").and_then(Value::as_str))
            .map(|n| n.strip_prefix("models/").unwrap_or(n).to_owned())
            .collect());
    }
    Err(ExitError::runtime("missing 'data' or 'models' array in /models response"))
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

        let gemini = r#"{"models":[{"name":"models/gemini-2.5-flash"},{"name":"models/gemini-2.5-pro"}]}"#;
        assert_eq!(extract_model_ids(gemini).unwrap(), vec!["gemini-2.5-flash", "gemini-2.5-pro"]);
    }

    #[test]
    fn rejects_invalid_models_payload() {
        assert!(extract_model_ids("not json").is_err());
        assert!(extract_model_ids(r#"{"unknown":[]}"#).is_err());
    }
}
