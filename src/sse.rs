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
    let mut data_buf = String::new();
    if !feed_sse_line(&first, &mut data_buf, &mut on_event)? {
        return Ok(());
    }
    let mut line = String::new();
    while reader
        .read_line(&mut line)
        .map_err(|e| ExitError::runtime(format!("read failed: {e}")))?
        > 0
    {
        if !feed_sse_line(&line, &mut data_buf, &mut on_event)? {
            return Ok(());
        }
        line.clear();
    }
    flush_sse_event(&mut data_buf, &mut on_event)?;
    Ok(())
}

fn feed_sse_line<F>(line: &str, data_buf: &mut String, on_event: &mut F) -> Result<bool, ExitError>
where
    F: FnMut(Value) -> Result<bool, ExitError>,
{
    let trimmed_end = line.trim_end_matches(['\r', '\n']);
    if trimmed_end.is_empty() {
        return flush_sse_event(data_buf, on_event);
    }
    if let Some(rest) = trimmed_end.strip_prefix("data:") {
        let payload = rest.strip_prefix(' ').unwrap_or(rest);
        if !data_buf.is_empty() {
            data_buf.push('\n');
        }
        data_buf.push_str(payload);
    }
    Ok(true)
}

fn flush_sse_event<F>(data_buf: &mut String, on_event: &mut F) -> Result<bool, ExitError>
where
    F: FnMut(Value) -> Result<bool, ExitError>,
{
    let payload = data_buf.trim();
    if payload.is_empty() || payload == "[DONE]" {
        data_buf.clear();
        return Ok(true);
    }
    let val: Value = serde_json::from_str(payload)
        .map_err(|e| ExitError::runtime(format!("invalid SSE JSON: {e}")))?;
    data_buf.clear();
    on_event(val)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use crate::calls::extract_calls;
    use crate::extract::{ExtractMode, extract_stream};
    use crate::meta::extract_meta;

    #[test]
    fn handles_no_space_and_multiline_sse_data_across_extract_meta_calls() {
        // Mixes `data:{...}` (no space after colon) and multi-line `data:` JSON split across lines.
        let sse = concat!(
            ": keep-alive comment\n",
            "data:{\"id\":\"chatcmpl-ml\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"Hi \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":\n",
            "data: {\"content\":\"there\",\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"ping\",\"arguments\":\"{\\\"x\\\":1}\"}}]},\n",
            "data: \"finish_reason\":\"tool_calls\"}]}\n\n",
            "data:[DONE]\n\n",
        );

        let mut text = Vec::new();
        extract_stream(Cursor::new(sse), &mut text, ExtractMode::Text, false).unwrap();
        assert_eq!(String::from_utf8(text).unwrap(), "Hi there");

        let meta = extract_meta(Cursor::new(sse)).unwrap();
        assert_eq!(meta["id"], "chatcmpl-ml");
        assert_eq!(meta["model"], "gpt-4o");
        assert_eq!(meta["finish_reason"], "tool_calls");

        let calls = extract_calls(Cursor::new(sse)).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].call_id, "c1");
        assert_eq!(calls[0].name, "ping");
        assert_eq!(calls[0].arguments["x"], 1);
    }

    #[test]
    fn captures_openai_final_usage_chunk_with_empty_choices() {
        let sse = concat!(
            "data: {\"id\":\"chatcmpl-u1\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"},\"finish_reason\":null}],\"usage\":null}\n\n",
            "data: {\"id\":\"chatcmpl-u1\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
            "data: {\"id\":\"chatcmpl-u1\",\"model\":\"gpt-4o\",\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":3,\"total_tokens\":15}}\n\n",
            "data: [DONE]\n\n",
        );

        let mut text = Vec::new();
        extract_stream(Cursor::new(sse), &mut text, ExtractMode::Text, false).unwrap();
        assert_eq!(String::from_utf8(text).unwrap(), "Hello");

        let mut usage_bytes = Vec::new();
        extract_stream(Cursor::new(sse), &mut usage_bytes, ExtractMode::Usage, false).unwrap();
        let usage: serde_json::Value = serde_json::from_slice(&usage_bytes).unwrap();
        assert_eq!(usage["prompt_tokens"], 12);
        assert_eq!(usage["completion_tokens"], 3);
        assert_eq!(usage["total_tokens"], 15);

        let meta = extract_meta(Cursor::new(sse)).unwrap();
        assert_eq!(meta["id"], "chatcmpl-u1");
        assert_eq!(meta["model"], "gpt-4o");
        assert_eq!(meta["finish_reason"], "stop");
        assert_eq!(meta["usage"]["total_tokens"], 15);
    }
}
