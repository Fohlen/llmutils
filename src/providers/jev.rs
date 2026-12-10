//! TypeSafe Jev Decisions wire-format builder (`POST /decisions`).
//!
//! Maps `ldecide` CLI flags (`--predicate`, `--choice`, `--score`) into Jev's
//! keyed `questions` object (`noul`, `choice` with object `criteria`, and `score`
//! with ordered array `criteria`) and `state` input field.

use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::config::{EXIT_RUNTIME, EXIT_USAGE};

/// Default model used by `ldecide -p jev` when `-m`/`LDECIDE_MODEL` is unset.
pub const DEFAULT_DECISION_MODEL: &str = "typesafe/jev-latest";

/// Build a TypeSafe Jev `POST /decisions` JSON payload from CLI questions and/or a questions file.
pub fn build_decisions(
    model: &str,
    state: &str,
    cli_questions: &[Value],
    file: Option<&Path>,
) -> Result<String, (u8, String)> {
    let mut qmap = Map::new();
    if let Some(p) = file {
        let val = load_json_file(p)?;
        let obj = val
            .as_object()
            .ok_or_else(|| (EXIT_USAGE, "--questions must be a JSON object for jev".to_owned()))?;
        for (k, v) in obj {
            qmap.insert(k.clone(), v.clone());
        }
    }
    for (idx, q) in cli_questions.iter().enumerate() {
        qmap.insert(format!("q{}", idx + 1), to_jev_question(q));
    }
    if qmap.is_empty() {
        return Err((
            EXIT_USAGE,
            "missing questions: pass --predicate, --choice, --score, or --questions".to_owned(),
        ));
    }
    Ok(json!({ "model": model, "state": state, "questions": Value::Object(qmap) }).to_string())
}

fn to_jev_question(q: &Value) -> Value {
    let instr = q.get("instructions").and_then(Value::as_str).unwrap_or("");
    match q.get("type").and_then(Value::as_str) {
        Some("predicate") => json!({ "type": "noul", "instructions": instr }),
        Some("choice") => {
            let mut criteria = Map::new();
            if let Some(arr) = q.get("choices").and_then(Value::as_array) {
                for c in arr.iter().filter_map(Value::as_str) {
                    criteria.insert(c.into(), json!(c));
                }
            }
            json!({ "type": "choice", "instructions": instr, "criteria": Value::Object(criteria) })
        }
        Some("score") => {
            let criteria = q.get("levels").cloned().unwrap_or_else(|| json!([]));
            json!({ "type": "score", "instructions": instr, "criteria": criteria })
        }
        _ => q.clone(),
    }
}

fn load_json_file(path: &Path) -> Result<Value, (u8, String)> {
    let raw = fs::read_to_string(path)
        .map_err(|e| (EXIT_RUNTIME, format!("failed reading '{}': {e}", path.display())))?;
    serde_json::from_str(&raw)
        .map_err(|e| (EXIT_USAGE, format!("invalid JSON in '{}': {e}", path.display())))
}
