//! Google Gemini wire-format compiler (`POST /v1beta/models/{model}:generateContent`).
//!
//! Translates Open Responses documents into Gemini `generateContent` /
//! `streamGenerateContent` payloads, including `systemInstruction`,
//! `generationConfig` (structured outputs & `thinkingConfig`), `tools`, and
//! `inlineData` attachments.

use serde_json::{Map, Value, json};

use crate::config::ConfigError;
use crate::providers::{ChatRequest, CompiledRequest, ReasoningEffort, RequestOverrides, json_schema_format, u32_field};

/// Build a single-turn Gemini `generateContent` JSON object from a [`ChatRequest`].
pub fn build_chat(req: &ChatRequest) -> Value {
    let mut out = Map::new();
    out.insert("contents".into(), json!([{"role": "user", "parts": [{"text": req.prompt}]}]));
    if let Some(sys) = &req.system {
        out.insert("systemInstruction".into(), json!({"parts": [{"text": sys}]}));
    }
    let gen_cfg = build_gen_config(req.temperature, req.max_tokens, req.reasoning_effort, None);
    if !gen_cfg.is_empty() {
        out.insert("generationConfig".into(), Value::Object(gen_cfg));
    }
    Value::Object(out)
}

/// Translate an Open Responses document into a Gemini `generateContent` request.
pub fn compile_request(
    src: &Map<String, Value>,
    ov: &RequestOverrides,
) -> Result<CompiledRequest, ConfigError> {
    let mut out = Map::new();
    out.insert("contents".into(), Value::Array(input_to_contents(src.get("input"))?));
    if let Some(sys) = ov.system.as_deref().or_else(|| src.get("instructions").and_then(Value::as_str)) {
        out.insert("systemInstruction".into(), json!({"parts": [{"text": sys}]}));
    }
    let temp = ov.temperature.or_else(|| src.get("temperature").and_then(Value::as_f64));
    let max_tok = ov.max_tokens.or_else(|| u32_field(src, "max_output_tokens"));
    let effort = ov.reasoning_effort.or_else(|| {
        src.get("reasoning").and_then(|r| r.get("effort")).and_then(Value::as_str).and_then(|s| ReasoningEffort::parse(s).ok())
    });
    let schema = json_schema_format(src).and_then(|f| f.get("schema"));
    let gen_cfg = build_gen_config(temp, max_tok, effort, schema);
    if !gen_cfg.is_empty() {
        out.insert("generationConfig".into(), Value::Object(gen_cfg));
    }
    if let Some(tools) = src.get("tools").and_then(Value::as_array) {
        let decls = compile_tools(tools);
        if !decls.is_empty() {
            out.insert("tools".into(), json!([{ "functionDeclarations": decls }]));
        }
    }
    Ok(CompiledRequest { body: Value::Object(out).to_string(), extra_headers: Vec::new() })
}

fn build_gen_config(
    temperature: Option<f64>,
    max_tokens: Option<u32>,
    effort: Option<ReasoningEffort>,
    schema: Option<&Value>,
) -> Map<String, Value> {
    let mut cfg = Map::new();
    if let Some(t) = temperature { cfg.insert("temperature".into(), json!(t)); }
    if let Some(m) = max_tokens { cfg.insert("maxOutputTokens".into(), json!(m)); }
    if let Some(e) = effort {
        cfg.insert("thinkingConfig".into(), json!({
            "includeThoughts": true,
            "thinkingBudget": e.anthropic_budget_tokens(),
        }));
    }
    if let Some(s) = schema {
        cfg.insert("responseMimeType".into(), json!("application/json"));
        cfg.insert("responseJsonSchema".into(), s.clone());
    }
    cfg
}

fn input_to_contents(input: Option<&Value>) -> Result<Vec<Value>, ConfigError> {
    match input {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(vec![json!({"role": "user", "parts": [{"text": s}]})]),
        Some(Value::Array(items)) if !items.is_empty() => items.iter().map(item_to_content).collect(),
        _ => Err(ConfigError::usage("--request JSON must contain a non-empty 'input'")),
    }
}

fn item_to_content(item: &Value) -> Result<Value, ConfigError> {
    match item.get("type").and_then(Value::as_str) {
        Some("function_call") => return Ok(function_call_to_content(item)),
        Some("function_call_output") => return Ok(function_output_to_content(item)),
        _ => {}
    }
    let role = match item.get("role").and_then(Value::as_str).unwrap_or("user") {
        "assistant" => "model",
        _ => "user",
    };
    let parts = match item.get("content") {
        Some(Value::String(s)) => vec![json!({"text": s})],
        Some(Value::Array(arr)) => arr.iter().map(part_to_wire).collect::<Result<Vec<_>, _>>()?,
        _ => return Err(ConfigError::usage("unsupported input item in --request JSON")),
    };
    Ok(json!({"role": role, "parts": parts}))
}

fn function_call_to_content(item: &Value) -> Value {
    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
    let args_str = item.get("arguments").and_then(Value::as_str).unwrap_or("{}");
    let args: Value = serde_json::from_str(args_str).unwrap_or_else(|_| json!({}));
    json!({ "role": "model", "parts": [{ "functionCall": { "name": name, "args": args } }] })
}

fn function_output_to_content(item: &Value) -> Value {
    let name = item.get("call_id").and_then(Value::as_str).unwrap_or("");
    let output = item.get("output").and_then(Value::as_str).unwrap_or("");
    json!({ "role": "user", "parts": [{ "functionResponse": { "name": name, "response": { "output": output } } }] })
}

fn part_to_wire(part: &Value) -> Result<Value, ConfigError> {
    match part.get("type").and_then(Value::as_str) {
        Some("input_text" | "output_text" | "text") => {
            Ok(json!({ "text": part.get("text").and_then(Value::as_str).unwrap_or("") }))
        }
        Some("input_image") => {
            let url = part.get("image_url").and_then(Value::as_str).ok_or_else(|| ConfigError::usage("input_image missing 'image_url'"))?;
            inline_data(url)
        }
        Some("input_file") => {
            let data = part.get("file_data").and_then(Value::as_str).ok_or_else(|| ConfigError::usage("input_file missing 'file_data'"))?;
            inline_data(data)
        }
        other => Err(ConfigError::usage(format!("unsupported content part type '{other:?}'"))),
    }
}

fn inline_data(url: &str) -> Result<Value, ConfigError> {
    let rest = url.strip_prefix("data:").ok_or_else(|| ConfigError::usage("Gemini attachments require base64 data: URLs"))?;
    let (mime, data) = rest.split_once(";base64,").ok_or_else(|| ConfigError::usage("expected ';base64,' in data URL"))?;
    Ok(json!({ "inlineData": { "mimeType": mime, "data": data } }))
}

fn compile_tools(tools: &[Value]) -> Vec<Value> {
    tools.iter().filter(|t| t.get("type").and_then(Value::as_str) == Some("function")).map(|t| {
        let mut obj = Map::new();
        if let Some(v) = t.get("name") { obj.insert("name".into(), v.clone()); }
        if let Some(v) = t.get("description") { obj.insert("description".into(), v.clone()); }
        if let Some(v) = t.get("parameters") { obj.insert("parameters".into(), v.clone()); }
        Value::Object(obj)
    }).collect()
}
