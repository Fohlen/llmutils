//! Normalized response metadata (`id`, `model`, `finish_reason`, `usage`) extractor for `lmeta`.

use std::io::BufRead;

use serde_json::{Map, Value};

use crate::config::ExitError;
use crate::sse::{ResponseStream, for_each_sse_event, open_stream};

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
pub fn extract_meta<R: BufRead>(reader: R) -> Result<Value, ExitError> {
    let mut acc = MetaAcc::default();
    match open_stream(reader)? {
        ResponseStream::Empty => return Ok(Value::Object(Map::new())),
        ResponseStream::Json(val) => acc.absorb(&val),
        ResponseStream::Sse { first, rest } => {
            for_each_sse_event(first, rest, |val| {
                acc.absorb(&val);
                Ok(true)
            })?;
        }
    }
    Ok(acc.into_value())
}

fn first_str<'a>(v: &'a Value, pointers: &[&str]) -> Option<&'a str> {
    pointers.iter().find_map(|p| v.pointer(p).and_then(Value::as_str))
}

fn first_obj<'a>(v: &'a Value, pointers: &[&str]) -> Option<&'a Map<String, Value>> {
    pointers.iter().find_map(|p| v.pointer(p).and_then(Value::as_object))
}
