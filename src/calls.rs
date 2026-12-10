//! Tool/function call extractor powering `lcalls` across OpenAI Chat, Responses, and Anthropic.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde_json::{Value, json};

use crate::config::ExitError;

/// Normalized tool/function invocation extracted from a provider response.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// Provider-assigned call identifier used to correlate tool results.
    pub call_id: String,
    /// Invoked function/tool name.
    pub name: String,
    /// Parsed JSON arguments object (or raw string if arguments were not valid JSON).
    pub arguments: Value,
}

impl ToolCall {
    /// Serialize this call to the `lcalls` JSONL schema (`{"call_id","name","arguments"}`).
    pub fn to_json(&self) -> Value {
        json!({ "call_id": self.call_id, "name": self.name, "arguments": self.arguments })
    }
}

#[derive(Default)]
struct PartialCall {
    call_id: String,
    name: String,
    args_buf: String,
    args_val: Option<Value>,
}

impl PartialCall {
    fn finish(self) -> ToolCall {
        let arguments = self.args_val.unwrap_or_else(|| parse_args_str(&self.args_buf));
        ToolCall { call_id: self.call_id, name: self.name, arguments }
    }
}

/// Extract all tool/function calls from a JSON or SSE provider response stream.
pub fn extract_calls<R: BufRead>(mut reader: R) -> Result<Vec<ToolCall>, ExitError> {
    let Some(first) = read_first_non_empty(&mut reader)? else { return Ok(Vec::new()); };
    if first.trim_start().starts_with('{') {
        let mut buf = first;
        reader.read_to_string(&mut buf).map_err(|e| ExitError::runtime(format!("read failed: {e}")))?;
        let val: Value = serde_json::from_str(&buf).map_err(|e| ExitError::runtime(format!("invalid JSON: {e}")))?;
        return Ok(extract_json_calls(&val));
    }
    let mut acc: BTreeMap<String, PartialCall> = BTreeMap::new();
    absorb_sse_line(&first, &mut acc)?;
    let mut line = String::new();
    while reader.read_line(&mut line).map_err(|e| ExitError::runtime(format!("read failed: {e}")))? > 0 {
        absorb_sse_line(&line, &mut acc)?;
        line.clear();
    }
    Ok(acc.into_values().filter(|c| !c.name.is_empty()).map(PartialCall::finish).collect())
}

fn read_first_non_empty<R: BufRead>(reader: &mut R) -> Result<Option<String>, ExitError> {
    let mut line = String::new();
    while reader.read_line(&mut line).map_err(|e| ExitError::runtime(format!("read failed: {e}")))? > 0 {
        if !line.trim().is_empty() { return Ok(Some(line)); }
        line.clear();
    }
    Ok(None)
}

fn extract_json_calls(v: &Value) -> Vec<ToolCall> {
    if let Some(arr) = v.pointer("/choices/0/message/tool_calls").and_then(Value::as_array) {
        return arr.iter().filter_map(parse_openai_chat_call).collect();
    }
    if let Some(arr) = v.get("output").and_then(Value::as_array) {
        return arr.iter().filter_map(parse_responses_call).collect();
    }
    if let Some(arr) = v.get("content").and_then(Value::as_array) {
        return arr.iter().filter_map(parse_anthropic_call).collect();
    }
    if let Some(arr) = v.pointer("/candidates/0/content/parts").and_then(Value::as_array) {
        return arr.iter().filter_map(parse_gemini_call).collect();
    }
    Vec::new()
}

fn parse_openai_chat_call(v: &Value) -> Option<ToolCall> {
    let call_id = v.get("id").and_then(Value::as_str)?.to_owned();
    let name = v.pointer("/function/name").and_then(Value::as_str)?.to_owned();
    let args = v.pointer("/function/arguments").and_then(Value::as_str).unwrap_or("{}");
    Some(ToolCall { call_id, name, arguments: parse_args_str(args) })
}

fn parse_responses_call(v: &Value) -> Option<ToolCall> {
    if v.get("type").and_then(Value::as_str) != Some("function_call") { return None; }
    let call_id = v.get("call_id").and_then(Value::as_str)?.to_owned();
    let name = v.get("name").and_then(Value::as_str)?.to_owned();
    let args = v.get("arguments").and_then(Value::as_str).unwrap_or("{}");
    Some(ToolCall { call_id, name, arguments: parse_args_str(args) })
}

fn parse_anthropic_call(v: &Value) -> Option<ToolCall> {
    if v.get("type").and_then(Value::as_str) != Some("tool_use") { return None; }
    let call_id = v.get("id").and_then(Value::as_str)?.to_owned();
    let name = v.get("name").and_then(Value::as_str)?.to_owned();
    let arguments = v.get("input").cloned().unwrap_or_else(|| json!({}));
    Some(ToolCall { call_id, name, arguments })
}

fn parse_gemini_call(v: &Value) -> Option<ToolCall> {
    let fc = v.get("functionCall")?;
    let name = fc.get("name").and_then(Value::as_str)?.to_owned();
    let call_id = fc.get("id").and_then(Value::as_str).unwrap_or(&name).to_owned();
    let arguments = fc.get("args").cloned().unwrap_or_else(|| json!({}));
    Some(ToolCall { call_id, name, arguments })
}

fn absorb_sse_line(line: &str, acc: &mut BTreeMap<String, PartialCall>) -> Result<(), ExitError> {
    let Some(payload) = line.strip_prefix("data:").map(str::trim) else { return Ok(()); };
    if payload.is_empty() || payload == "[DONE]" { return Ok(()); }
    let v: Value = serde_json::from_str(payload).map_err(|e| ExitError::runtime(format!("invalid SSE JSON: {e}")))?;
    absorb_openai_chat_sse(&v, acc);
    absorb_responses_sse(&v, acc);
    absorb_anthropic_sse(&v, acc);
    absorb_gemini_sse(&v, acc);
    Ok(())
}

fn absorb_gemini_sse(v: &Value, acc: &mut BTreeMap<String, PartialCall>) {
    let Some(parts) = v.pointer("/candidates/0/content/parts").and_then(Value::as_array) else { return; };
    for (idx, part) in parts.iter().enumerate() {
        if let Some(call) = parse_gemini_call(part) {
            let key = format!("gem:{:04}:{}", acc.len() + idx, call.call_id);
            acc.insert(key, PartialCall {
                call_id: call.call_id,
                name: call.name,
                args_buf: String::new(),
                args_val: Some(call.arguments),
            });
        }
    }
}

fn absorb_openai_chat_sse(v: &Value, acc: &mut BTreeMap<String, PartialCall>) {
    let Some(arr) = v.pointer("/choices/0/delta/tool_calls").and_then(Value::as_array) else { return; };
    for tc in arr {
        let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0);
        let entry = acc.entry(format!("oai:{idx:04}")).or_default();
        if let Some(id) = tc.get("id").and_then(Value::as_str) { entry.call_id = id.to_owned(); }
        if let Some(n) = tc.pointer("/function/name").and_then(Value::as_str) { entry.name.push_str(n); }
        if let Some(a) = tc.pointer("/function/arguments").and_then(Value::as_str) { entry.args_buf.push_str(a); }
    }
}

fn absorb_responses_sse(v: &Value, acc: &mut BTreeMap<String, PartialCall>) {
    match v.get("type").and_then(Value::as_str) {
        Some("response.output_item.added" | "response.output_item.done") => {
            let Some(item) = v.get("item") else { return; };
            if item.get("type").and_then(Value::as_str) != Some("function_call") { return; }
            let key = item.get("id").or_else(|| item.get("call_id")).and_then(Value::as_str).unwrap_or("0");
            let entry = acc.entry(format!("resp:{key}")).or_default();
            if let Some(id) = item.get("call_id").and_then(Value::as_str) { entry.call_id = id.to_owned(); }
            if let Some(n) = item.get("name").and_then(Value::as_str) { entry.name = n.to_owned(); }
            if let Some(a) = item.get("arguments").and_then(Value::as_str) && !a.is_empty() {
                entry.args_buf = a.to_owned();
            }
        }
        Some("response.function_call_arguments.delta") => {
            let key = v.get("item_id").and_then(Value::as_str).unwrap_or("0");
            if let Some(d) = v.get("delta").and_then(Value::as_str) {
                acc.entry(format!("resp:{key}")).or_default().args_buf.push_str(d);
            }
        }
        _ => {}
    }
}

fn absorb_anthropic_sse(v: &Value, acc: &mut BTreeMap<String, PartialCall>) {
    match v.get("type").and_then(Value::as_str) {
        Some("content_block_start") => {
            let Some(cb) = v.get("content_block") else { return; };
            if cb.get("type").and_then(Value::as_str) != Some("tool_use") { return; }
            let idx = v.get("index").and_then(Value::as_u64).unwrap_or(0);
            let entry = acc.entry(format!("ant:{idx:04}")).or_default();
            if let Some(id) = cb.get("id").and_then(Value::as_str) { entry.call_id = id.to_owned(); }
            if let Some(n) = cb.get("name").and_then(Value::as_str) { entry.name = n.to_owned(); }
        }
        Some("content_block_delta") => {
            if v.pointer("/delta/type").and_then(Value::as_str) != Some("input_json_delta") { return; }
            let idx = v.get("index").and_then(Value::as_u64).unwrap_or(0);
            if let Some(p) = v.pointer("/delta/partial_json").and_then(Value::as_str) {
                acc.entry(format!("ant:{idx:04}")).or_default().args_buf.push_str(p);
            }
        }
        _ => {}
    }
}

fn parse_args_str(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() { return json!({}); }
    serde_json::from_str(trimmed).unwrap_or_else(|_| Value::String(trimmed.to_owned()))
}
