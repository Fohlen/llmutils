//! Normalized response metadata (`id`, `model`, `finish_reason`, `usage`) extractor for `lmeta`.

use std::io::BufRead;

use serde_json::{Map, Value};

use crate::config::ExitError;

#[derive(Default)]
struct MetaAcc {
    id: Option<String>,
    model: Option<String>,
    finish_reason: Option<String>,
    usage: Map<String, Value>,
}

impl MetaAcc {
    fn absorb(&mut self, v: &Value) {
        if let Some(s) = first_str(v, &["/id", "/response/id", "/message/id", "/responseId"]) {
            self.id = Some(s.to_owned());
        }
        if let Some(s) = first_str(v, &["/model", "/response/model", "/message/model", "/modelVersion"]) {
            self.model = Some(s.to_owned());
        }
        if let Some(s) = first_str(
            v,
            &[
                "/choices/0/finish_reason",
                "/delta/stop_reason",
                "/stop_reason",
                "/response/status",
                "/status",
                "/candidates/0/finishReason",
            ],
        ) {
            self.finish_reason = Some(s.to_owned());
        }
        if let Some(u) = first_obj(v, &["/message/usage", "/response/usage", "/usage", "/usageMetadata"]) {
            for (k, val) in u {
                self.usage.insert(k.clone(), val.clone());
            }
        }
    }

    fn into_value(self) -> Value {
        let mut obj = Map::new();
        if let Some(id) = self.id {
            obj.insert("id".into(), Value::String(id));
        }
        if let Some(model) = self.model {
            obj.insert("model".into(), Value::String(model));
        }
        if let Some(reason) = self.finish_reason {
            obj.insert("finish_reason".into(), Value::String(reason));
        }
        if !self.usage.is_empty() {
            obj.insert("usage".into(), Value::Object(self.usage));
        }
        Value::Object(obj)
    }
}

/// Extract normalized metadata (`id`, `model`, `finish_reason`, `usage`) from a JSON or SSE stream.
pub fn extract_meta<R: BufRead>(mut reader: R) -> Result<Value, ExitError> {
    let Some(first_line) = read_first_non_empty(&mut reader)? else {
        return Ok(Value::Object(Map::new()));
    };
    let mut acc = MetaAcc::default();
    if first_line.trim_start().starts_with('{') {
        let mut buf = first_line;
        reader.read_to_string(&mut buf).map_err(|e| ExitError::runtime(format!("read failed: {e}")))?;
        let val: Value = serde_json::from_str(&buf).map_err(|e| ExitError::runtime(format!("invalid JSON: {e}")))?;
        acc.absorb(&val);
        return Ok(acc.into_value());
    }
    absorb_sse_line(&first_line, &mut acc)?;
    let mut line = String::new();
    while reader.read_line(&mut line).map_err(|e| ExitError::runtime(format!("read failed: {e}")))? > 0 {
        absorb_sse_line(&line, &mut acc)?;
        line.clear();
    }
    Ok(acc.into_value())
}

fn read_first_non_empty<R: BufRead>(reader: &mut R) -> Result<Option<String>, ExitError> {
    let mut line = String::new();
    while reader.read_line(&mut line).map_err(|e| ExitError::runtime(format!("read failed: {e}")))? > 0 {
        if !line.trim().is_empty() {
            return Ok(Some(line));
        }
        line.clear();
    }
    Ok(None)
}

fn absorb_sse_line(line: &str, acc: &mut MetaAcc) -> Result<(), ExitError> {
    let Some(payload) = line.strip_prefix("data:").map(str::trim) else {
        return Ok(());
    };
    if payload.is_empty() || payload == "[DONE]" {
        return Ok(());
    }
    let val: Value = serde_json::from_str(payload).map_err(|e| ExitError::runtime(format!("invalid SSE JSON: {e}")))?;
    acc.absorb(&val);
    Ok(())
}

fn first_str<'a>(v: &'a Value, pointers: &[&str]) -> Option<&'a str> {
    pointers.iter().find_map(|p| v.pointer(p).and_then(Value::as_str))
}

fn first_obj<'a>(v: &'a Value, pointers: &[&str]) -> Option<&'a Map<String, Value>> {
    pointers.iter().find_map(|p| v.pointer(p).and_then(Value::as_object))
}
