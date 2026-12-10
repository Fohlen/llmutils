//! Streaming JSON and SSE response extractors powering `ltext` and `lthink`.
//!
//! Stops reading immediately on `BrokenPipe` so downstream consumers like `| head -n 5`
//! cleanly abort upstream HTTP streams.

use std::io::{self, BufRead, Write};

use serde_json::Value;

use crate::config::ExitError;

/// Slice of a provider response to extract in [`extract_stream`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractMode {
    /// Assistant output text (`ltext`).
    Text,
    /// Reasoning / thinking traces (`lthink`).
    Thinking,
    /// Token usage JSON object.
    Usage,
}

/// Auto-detect JSON vs. SSE from `reader` and stream the requested [`ExtractMode`] to `out`.
pub fn extract_stream<R: BufRead, W: Write>(
    mut reader: R,
    out: &mut W,
    mode: ExtractMode,
    trailing_newline: bool,
) -> Result<(), ExitError> {
    let first = read_first_non_empty_line(&mut reader)?;
    let Some(first_line) = first else {
        return Ok(());
    };
    if first_line.trim_start().starts_with('{') {
        return handle_single_json(first_line, reader, out, mode, trailing_newline);
    }
    handle_sse_stream(first_line, reader, out, mode, trailing_newline)
}

fn read_first_non_empty_line<R: BufRead>(reader: &mut R) -> Result<Option<String>, ExitError> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| ExitError::runtime(format!("read failed: {e}")))?;
        if n == 0 {
            return Ok(None);
        }
        if !line.trim().is_empty() {
            return Ok(Some(line));
        }
    }
}

fn handle_single_json<R: BufRead, W: Write>(
    mut buf: String, mut reader: R, out: &mut W, mode: ExtractMode, trailing_newline: bool,
) -> Result<(), ExitError> {
    reader.read_to_string(&mut buf).map_err(|e| ExitError::runtime(format!("read failed: {e}")))?;
    let val: Value = serde_json::from_str(&buf).map_err(|e| ExitError::runtime(format!("invalid JSON: {e}")))?;
    let text = match mode {
        ExtractMode::Text => extract_json_text(&val),
        ExtractMode::Thinking => extract_json_thinking(&val),
        ExtractMode::Usage => extract_usage(&val).map(|u| u.to_string()),
    };
    if let Some(content) = text
        && write_bytes(out, content.as_bytes())?
        && trailing_newline
        && !content.is_empty()
        && !content.ends_with('\n')
    {
        write_bytes(out, b"\n")?;
    }
    Ok(())
}

fn handle_sse_stream<R: BufRead, W: Write>(
    first_line: String, mut reader: R, out: &mut W, mode: ExtractMode, trailing_newline: bool,
) -> Result<(), ExitError> {
    let mut last_byte = None;
    let mut last_usage: Option<Value> = None;
    if !process_sse_line(&first_line, out, mode, &mut last_byte, &mut last_usage)? {
        return Ok(());
    }
    let mut line = String::new();
    while reader.read_line(&mut line).map_err(|e| ExitError::runtime(format!("read failed: {e}")))? > 0 {
        if !process_sse_line(&line, out, mode, &mut last_byte, &mut last_usage)? {
            return Ok(());
        }
        line.clear();
    }
    if mode == ExtractMode::Usage && let Some(usage) = last_usage {
        let s = usage.to_string();
        if !write_bytes(out, s.as_bytes())? { return Ok(()); }
        last_byte = s.as_bytes().last().copied();
    }
    if trailing_newline && last_byte.is_some_and(|b| b != b'\n') {
        write_bytes(out, b"\n")?;
    }
    Ok(())
}

fn process_sse_line<W: Write>(
    line: &str, out: &mut W, mode: ExtractMode, last_byte: &mut Option<u8>, last_usage: &mut Option<Value>,
) -> Result<bool, ExitError> {
    let Some(payload) = line.strip_prefix("data:").map(str::trim) else { return Ok(true); };
    if payload.is_empty() || payload == "[DONE]" { return Ok(true); }
    let val: Value = serde_json::from_str(payload).map_err(|e| ExitError::runtime(format!("invalid SSE JSON: {e}")))?;
    if mode == ExtractMode::Usage {
        if let Some(u) = extract_usage(&val) { *last_usage = Some(u); }
        return Ok(true);
    }
    let piece = match mode {
        ExtractMode::Text => extract_sse_text(&val),
        ExtractMode::Thinking => extract_sse_thinking(&val),
        ExtractMode::Usage => None,
    };
    if let Some(text) = piece.filter(|t| !t.is_empty()) {
        if !write_bytes(out, text.as_bytes())? {
            return Ok(false);
        }
        *last_byte = text.as_bytes().last().copied();
    }
    Ok(true)
}

fn write_bytes<W: Write>(out: &mut W, bytes: &[u8]) -> Result<bool, ExitError> {
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(ExitError::runtime(format!("write failed: {e}"))),
    }
}

fn extract_sse_text(v: &Value) -> Option<String> {
    if let Some(s) = v.pointer("/choices/0/delta/content").and_then(Value::as_str) {
        return Some(s.to_owned());
    }
    if v.get("type").and_then(Value::as_str) == Some("response.output_text.delta") {
        return v.get("delta").and_then(Value::as_str).map(str::to_owned);
    }
    if v.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") {
        return v.pointer("/delta/text").and_then(Value::as_str).map(str::to_owned);
    }
    extract_gemini_parts(v, false)
}

fn extract_sse_thinking(v: &Value) -> Option<String> {
    if let Some(s) = v
        .pointer("/choices/0/delta/reasoning_content")
        .or_else(|| v.pointer("/choices/0/delta/reasoning"))
        .and_then(Value::as_str)
    {
        return Some(s.to_owned());
    }
    if matches!(
        v.get("type").and_then(Value::as_str),
        Some("response.reasoning_text.delta" | "response.reasoning_summary_text.delta")
    ) {
        return v.get("delta").and_then(Value::as_str).map(str::to_owned);
    }
    if v.pointer("/delta/type").and_then(Value::as_str) == Some("thinking_delta") {
        return v.pointer("/delta/thinking").and_then(Value::as_str).map(str::to_owned);
    }
    extract_gemini_parts(v, true)
}

fn extract_json_text(v: &Value) -> Option<String> {
    if let Some(s) = v.pointer("/choices/0/message/content").and_then(Value::as_str) {
        return Some(s.to_owned());
    }
    if let Some(arr) = v.get("content").and_then(Value::as_array) {
        return join_blocks(arr, "text", "text");
    }
    if let Some(outputs) = v.get("output").and_then(Value::as_array) {
        return extract_responses_blocks(outputs, "content", "output_text", "text");
    }
    extract_gemini_parts(v, false)
}

fn extract_json_thinking(v: &Value) -> Option<String> {
    if let Some(s) = v
        .pointer("/choices/0/message/reasoning_content")
        .or_else(|| v.pointer("/choices/0/message/reasoning"))
        .and_then(Value::as_str)
    {
        return Some(s.to_owned());
    }
    if let Some(arr) = v.get("content").and_then(Value::as_array) {
        return join_blocks(arr, "thinking", "thinking");
    }
    if let Some(outputs) = v.get("output").and_then(Value::as_array) {
        return extract_responses_blocks(outputs, "summary", "summary_text", "text");
    }
    extract_gemini_parts(v, true)
}

fn extract_gemini_parts(v: &Value, want_thought: bool) -> Option<String> {
    let parts = v.pointer("/candidates/0/content/parts")?.as_array()?;
    let mut out = String::new();
    for p in parts {
        let is_thought = p.get("thought").and_then(Value::as_bool).unwrap_or(false);
        if is_thought == want_thought
            && let Some(s) = p.get("text").and_then(Value::as_str)
        {
            out.push_str(s);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn extract_responses_blocks(
    outputs: &[Value],
    container: &str,
    block_type: &str,
    field: &str,
) -> Option<String> {
    let mut parts = Vec::new();
    for item in outputs {
        if let Some(blocks) = item.get(container).and_then(Value::as_array)
            && let Some(text) = join_blocks(blocks, block_type, field)
        {
            parts.push(text);
        }
    }
    (!parts.is_empty()).then(|| parts.concat())
}

fn join_blocks(blocks: &[Value], block_type: &str, field: &str) -> Option<String> {
    let mut out = String::new();
    for b in blocks {
        if b.get("type").and_then(Value::as_str) == Some(block_type)
            && let Some(s) = b.get(field).and_then(Value::as_str)
        {
            out.push_str(s);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn extract_usage(v: &Value) -> Option<Value> {
    v.get("usage")
        .filter(|u| !u.is_null())
        .or_else(|| v.pointer("/response/usage").filter(|u| !u.is_null()))
        .or_else(|| v.pointer("/message/usage").filter(|u| !u.is_null()))
        .cloned()
}
