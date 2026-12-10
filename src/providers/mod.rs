pub mod anthropic;
pub mod jev;
pub mod openai;

use std::path::Path;

use serde_json::Value;

use crate::config::EXIT_USAGE;

pub fn build_decision_body(
    proto: &str,
    model: &str,
    input: &str,
    cli_questions: &[Value],
    file: Option<&Path>,
) -> Result<String, (u8, String)> {
    match proto {
        "openai" => openai::build_decisions(model, input, cli_questions, file),
        "jev" => jev::build_decisions(model, input, cli_questions, file),
        other => Err((EXIT_USAGE, format!("unsupported provider '{other}' (expected 'openai' or 'jev')"))),
    }
}
