use serde_json::{Map, Value, json};

pub fn attach_tools_value(req: &mut Map<String, Value>, val: Value) -> Result<(), String> {
    let incoming = match val {
        Value::Array(arr) => arr,
        Value::Object(_) => vec![val],
        _ => return Err("tool definition must be a JSON object or array of objects".to_owned()),
    };
    let entry = req.entry("tools").or_insert_with(|| Value::Array(Vec::new()));
    let tools = entry.as_array_mut().ok_or_else(|| "existing 'tools' field is not an array".to_owned())?;
    for tool in incoming {
        tools.push(normalize_function_tool(tool)?);
    }
    Ok(())
}

fn normalize_function_tool(tool: Value) -> Result<Value, String> {
    let mut obj = match tool {
        Value::Object(m) => m,
        _ => return Err("each tool entry must be a JSON object".to_owned()),
    };
    if !obj.contains_key("type") {
        obj.insert("type".into(), json!("function"));
    }
    if obj.get("type").and_then(Value::as_str) == Some("function")
        && obj.get("name").and_then(Value::as_str).is_none_or(str::is_empty)
    {
        return Err("function tool requires non-empty 'name'".to_owned());
    }
    Ok(Value::Object(obj))
}

pub fn append_input_item(req: &mut Map<String, Value>, item: Value) -> Result<(), String> {
    if let Some(Value::String(prev)) = req.get("input").cloned() {
        req.insert(
            "input".into(),
            json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": prev}]}]),
        );
    }
    let entry = req.entry("input").or_insert_with(|| Value::Array(Vec::new()));
    let items = entry.as_array_mut().ok_or_else(|| "existing 'input' is not a string or array".to_owned())?;
    items.push(item);
    Ok(())
}

pub fn make_function_call_item(call_id: &str, name: &str, arguments: &str) -> Value {
    json!({ "type": "function_call", "call_id": call_id, "name": name, "arguments": arguments })
}

pub fn make_function_output_item(call_id: &str, output: &str) -> Value {
    json!({ "type": "function_call_output", "call_id": call_id, "output": output })
}

pub fn compile_openai_chat_tools(tools: &[Value]) -> Vec<Value> {
    tools.iter().filter(|t| t.get("type").and_then(Value::as_str) == Some("function")).map(|t| {
        let mut f = Map::new();
        for k in ["name", "description", "parameters", "strict"] {
            if let Some(v) = t.get(k) { f.insert(k.into(), v.clone()); }
        }
        json!({ "type": "function", "function": Value::Object(f) })
    }).collect()
}

pub fn compile_anthropic_tools(tools: &[Value]) -> Vec<Value> {
    tools.iter().filter(|t| t.get("type").and_then(Value::as_str) == Some("function")).map(|t| {
        let mut obj = Map::new();
        if let Some(v) = t.get("name") { obj.insert("name".into(), v.clone()); }
        if let Some(v) = t.get("description") { obj.insert("description".into(), v.clone()); }
        obj.insert("input_schema".into(), t.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}})));
        Value::Object(obj)
    }).collect()
}
