use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::config::{EXIT_RUNTIME, EXIT_USAGE};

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
