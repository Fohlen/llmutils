//! Shared JSON vs. SSE response framing helpers for `extract`, `meta`, and `calls`.

use std::io::BufRead;

use serde_json::Value;

use crate::config::ExitError;

pub(crate) enum ResponseStream<R> {
    Empty,
    Json(Value),
    Sse { first: String, rest: R },
}

pub(crate) fn open_stream<R: BufRead>(mut reader: R) -> Result<ResponseStream<R>, ExitError> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| ExitError::runtime(format!("read failed: {e}")))?;
        if n == 0 {
            return Ok(ResponseStream::Empty);
        }
        if !line.trim().is_empty() {
            break;
        }
    }
    if line.trim_start().starts_with('{') {
        reader
            .read_to_string(&mut line)
            .map_err(|e| ExitError::runtime(format!("read failed: {e}")))?;
        let val: Value = serde_json::from_str(&line)
            .map_err(|e| ExitError::runtime(format!("invalid JSON: {e}")))?;
        return Ok(ResponseStream::Json(val));
    }
    Ok(ResponseStream::Sse { first: line, rest: reader })
}

pub(crate) fn for_each_sse_event<R: BufRead, F>(
    first: String,
    mut reader: R,
    mut on_event: F,
) -> Result<(), ExitError>
where
    F: FnMut(Value) -> Result<bool, ExitError>,
{
    if let Some(val) = parse_sse_data(&first)?
        && !on_event(val)?
    {
        return Ok(());
    }
    let mut line = String::new();
    while reader
        .read_line(&mut line)
        .map_err(|e| ExitError::runtime(format!("read failed: {e}")))?
        > 0
    {
        if let Some(val) = parse_sse_data(&line)?
            && !on_event(val)?
        {
            return Ok(());
        }
        line.clear();
    }
    Ok(())
}

fn parse_sse_data(line: &str) -> Result<Option<Value>, ExitError> {
    let Some(payload) = line.strip_prefix("data:").map(str::trim) else {
        return Ok(None);
    };
    if payload.is_empty() || payload == "[DONE]" {
        return Ok(None);
    }
    serde_json::from_str(payload)
        .map(Some)
        .map_err(|e| ExitError::runtime(format!("invalid SSE JSON: {e}")))
}
