//! Open Responses tool definition and tool-call / tool-result item builders for `ltools`.

use serde_json::{Map, Value, json};

use crate::config::ExitError;

/// Attach one or more function tool definitions (object or array) onto `req["tools"]`.
pub fn attach_tools_value(req: &mut Map<String, Value>, val: Value) -> Result<(), ExitError> {
    let incoming = match val {
        Value::Array(arr) => arr,
        Value::Object(_) => vec![val],
        _ => return Err(ExitError::usage("tool definition must be a JSON object or array of objects")),
    };
    let entry = req.entry("tools").or_insert_with(|| Value::Array(Vec::new()));
    let tools = entry.as_array_mut().ok_or_else(|| ExitError::usage("existing 'tools' field is not an array"))?;
    for tool in incoming {
        tools.push(normalize_function_tool(tool)?);
    }
    Ok(())
}

fn normalize_function_tool(tool: Value) -> Result<Value, ExitError> {
    let mut obj = match tool {
        Value::Object(m) => m,
        _ => return Err(ExitError::usage("each tool entry must be a JSON object")),
    };
    if !obj.contains_key("type") {
        obj.insert("type".into(), json!("function"));
    }
    if obj.get("type").and_then(Value::as_str) == Some("function")
        && obj.get("name").and_then(Value::as_str).is_none_or(str::is_empty)
    {
        return Err(ExitError::usage("function tool requires non-empty 'name'"));
    }
    Ok(Value::Object(obj))
}

/// Append an Open Responses input item (such as `function_call` or `function_call_output`) to `req["input"]`.
pub fn append_input_item(req: &mut Map<String, Value>, item: Value) -> Result<(), ExitError> {
    if let Some(Value::String(prev)) = req.get("input").cloned() {
        req.insert(
            "input".into(),
            json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": prev}]}]),
        );
    }
    let entry = req.entry("input").or_insert_with(|| Value::Array(Vec::new()));
    let items = entry.as_array_mut().ok_or_else(|| ExitError::usage("existing 'input' is not a string or array"))?;
    items.push(item);
    Ok(())
}

/// Construct an Open Responses `function_call` input item.
pub fn make_function_call_item(call_id: &str, name: &str, arguments: &str) -> Value {
    json!({ "type": "function_call", "call_id": call_id, "name": name, "arguments": arguments })
}

/// Construct an Open Responses `function_call_output` input item.
pub fn make_function_output_item(call_id: &str, output: &str) -> Value {
    json!({ "type": "function_call_output", "call_id": call_id, "output": output })
}
