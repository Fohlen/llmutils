//! Reusable `-K`/`--flags` profile parser and `lflags` generator.
//!
//! Supports `curl`-style flags files (one flag per line, `#` comments, single/double
//! quotes without shell expansion) and `LLMUTILS_FLAGS` env-var expansion.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::config::{ConfigError, ExitError, env_non_empty};

/// Read and tokenize a `-K`/`--flags` file from disk.
pub fn parse_flags_file(path: &Path) -> Result<Vec<String>, ConfigError> {
    let content = fs::read_to_string(path)
        .map_err(|e| ConfigError::usage(format!("failed reading flags file '{}': {e}", path.display())))?;
    Ok(parse_flags_str(&content))
}

/// Tokenize flags-file text into CLI arguments (ignoring blank lines and `#` comments).
pub fn parse_flags_str(content: &str) -> Vec<String> {
    let mut args = Vec::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((flag, rest)) = split_flag_line(line) {
            args.push(flag.to_owned());
            args.push(unquote(rest));
        } else {
            args.push(line.to_owned());
        }
    }
    args
}

/// Expand `std::env::args()` with `LLMUTILS_FLAGS` and any `-K`/`--flags` files.
pub fn expand_env_args() -> Result<Vec<String>, ConfigError> {
    let mut iter = std::env::args();
    let bin = iter.next().unwrap_or_default();
    let raw: Vec<String> = iter.collect();
    let env_file = env_non_empty("LLMUTILS_FLAGS").map(PathBuf::from);
    let mut expanded = expand_cli_args(&raw, env_file)?;
    expanded.insert(0, bin);
    Ok(expanded)
}

/// Expand explicit `raw` CLI arguments (excluding `argv[0]`) with `env_file` and `-K` flags.
pub fn expand_cli_args(raw: &[String], env_file: Option<PathBuf>) -> Result<Vec<String>, ConfigError> {
    let mut files = Vec::new();
    let mut rest = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let arg = &raw[i];
        if arg == "--" {
            rest.extend_from_slice(&raw[i..]);
            break;
        }
        if arg == "-K" || arg == "--flags" {
            let next = raw.get(i + 1).ok_or_else(|| ConfigError::usage(format!("missing value for {arg}")))?;
            files.push(PathBuf::from(next));
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--flags=") {
            files.push(PathBuf::from(val));
            i += 1;
        } else {
            rest.push(arg.clone());
            i += 1;
        }
    }
    if files.is_empty() && let Some(p) = env_file {
        files.push(p);
    }
    let mut merged = Vec::new();
    for file in files {
        merged.extend(parse_flags_file(&file)?);
    }
    merged.extend(rest);
    Ok(merged)
}

/// Render a `-K`-compatible flags file for `model`, optionally validating against `lmodels --raw` JSON.
pub fn render_model_flags(
    models_json: Option<&str>,
    model_id: &str,
    provider: Option<&str>,
    base_url: Option<&str>,
) -> Result<String, ExitError> {
    let entry = match models_json {
        Some(raw) => Some(find_model_entry(raw, model_id)?),
        None => None,
    };
    let mut out = format!("# model: {model_id}\n");
    if let Some(m) = &entry {
        let summary = summarize_capabilities(m);
        if !summary.is_empty() {
            out.push_str(&format!("# {summary}\n"));
        }
    }
    if let Some(p) = provider {
        out.push_str(&format!("--provider {p}\n"));
    }
    if let Some(u) = base_url {
        out.push_str(&format!("--base-url {u}\n"));
    }
    out.push_str(&format!("--model {model_id}\n"));
    let max_out = entry.as_ref().and_then(|m| first_u64(m, &["/max_output_tokens", "/max_tokens"]));
    if let Some(n) = max_out {
        out.push_str(&format!("# --max-tokens {n}\n"));
    }
    let supports_reasoning = entry
        .as_ref()
        .and_then(|m| m.pointer("/capabilities/supports_reasoning").and_then(Value::as_bool))
        .unwrap_or(true);
    if supports_reasoning {
        out.push_str("# --reasoning-effort medium\n");
    }
    out.push_str("# --temperature 0.2\n");
    Ok(out)
}

fn find_model_entry(raw: &str, model_id: &str) -> Result<Value, ExitError> {
    let parsed: Value = serde_json::from_str(raw).map_err(|e| ExitError::runtime(format!("invalid /models JSON: {e}")))?;
    let data = parsed
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| ExitError::runtime("missing 'data' array in /models JSON"))?;
    data.iter()
        .find(|m| m.get("id").and_then(Value::as_str) == Some(model_id))
        .cloned()
        .ok_or_else(|| ExitError::runtime(format!("model '{model_id}' not found in /models JSON")))
}

fn summarize_capabilities(m: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(n) = first_u64(m, &["/context_length", "/max_input_tokens"]) {
        parts.push(format!("context={n}"));
    }
    if let Some(n) = first_u64(m, &["/max_output_tokens", "/max_tokens"]) {
        parts.push(format!("max_output={n}"));
    }
    for (label, ptr) in [
        ("schema", "/capabilities/supports_response_schema"),
        ("reasoning", "/capabilities/supports_reasoning"),
        ("tools", "/capabilities/supports_tool_choice"),
    ] {
        if let Some(b) = m.pointer(ptr).and_then(Value::as_bool) {
            parts.push(format!("{label}={b}"));
        }
    }
    if let Some(mods) = m.pointer("/capabilities/input_modalities").and_then(Value::as_array) {
        let list: Vec<&str> = mods.iter().filter_map(Value::as_str).collect();
        if !list.is_empty() {
            parts.push(format!("inputs={}", list.join(",")));
        }
    }
    parts.join(" ")
}

fn split_flag_line(line: &str) -> Option<(&str, &str)> {
    let idx = line.find(char::is_whitespace)?;
    let (flag, rest) = line.split_at(idx);
    Some((flag, rest.trim()))
}

fn unquote(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return s[1..s.len() - 1].to_owned();
    }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        return unescape_double_quoted(&s[1..s.len() - 1]);
    }
    s.to_owned()
}

fn unescape_double_quoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(next @ ('"' | '\\')) => out.push(next),
            Some(other) => { out.push('\\'); out.push(other); }
            None => out.push('\\'),
        }
    }
    out
}

fn first_u64(v: &Value, ptrs: &[&str]) -> Option<u64> {
    ptrs.iter().find_map(|p| v.pointer(p).and_then(Value::as_u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags_file_lines_and_quotes() {
        let src = "# comment\n--model gpt-4o\n--system \"Be concise.\"\n--no-stream\n";
        assert_eq!(parse_flags_str(src), vec!["--model", "gpt-4o", "--system", "Be concise.", "--no-stream"]);
    }
}
