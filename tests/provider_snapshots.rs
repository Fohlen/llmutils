use llmutils::attach::append_attachment_parts;
use llmutils::providers::openresponses::{append_message, attach_json_schema, parse_or_wrap_input};
use llmutils::providers::{ChatProtocol, ReasoningEffort, RequestOverrides, compile_request};
use llmutils::tools::{
    append_input_item, attach_tools_value, make_function_call_item, make_function_output_item,
};
use serde_json::{Value, json};

fn complex_request_json() -> String {
    let mut doc = parse_or_wrap_input("Analyze the attached chart and invoice.");
    append_message(&mut doc, "system", "Be concise and return valid JSON.").unwrap();
    append_attachment_parts(
        &mut doc,
        vec![
            json!({ "type": "input_image", "image_url": "data:image/png;base64,iVBORw0KGgo=" }),
            json!({ "type": "input_file", "filename": "inv.pdf", "file_data": "data:application/pdf;base64,JVBERi0x" }),
        ],
    )
    .unwrap();
    attach_tools_value(
        &mut doc,
        json!({
            "name": "lookup_rate",
            "description": "Look up an FX rate",
            "parameters": {
                "type": "object",
                "properties": { "currency": { "type": "string" } },
                "required": ["currency"],
                "additionalProperties": false
            }
        }),
    )
    .unwrap();
    append_input_item(&mut doc, make_function_call_item("call_1", "lookup_rate", r#"{"currency":"EUR"}"#)).unwrap();
    append_input_item(&mut doc, make_function_output_item("call_1", r#"{"rate":1.08}"#)).unwrap();
    attach_json_schema(
        &mut doc,
        "invoice_summary",
        true,
        json!({
            "type": "object",
            "properties": {
                "total": { "type": "number" },
                "currency": { "type": "string" }
            },
            "required": ["total", "currency"],
            "additionalProperties": false
        }),
    )
    .unwrap();
    Value::Object(doc).to_string()
}

fn sample_overrides() -> RequestOverrides {
    RequestOverrides {
        model: Some("test-model".into()),
        system: None,
        temperature: Some(0.2),
        max_tokens: Some(2048),
        reasoning_effort: Some(ReasoningEffort::Medium),
        stream: true,
    }
}

fn snapshot_payload(protocol: ChatProtocol) -> Value {
    let compiled = compile_request(protocol, &complex_request_json(), &sample_overrides()).unwrap();
    let body: Value = serde_json::from_str(&compiled.body).unwrap();
    json!({
        "extra_headers": compiled.extra_headers,
        "body": body,
    })
}

#[test]
fn snapshot_openai_chat_wire_payload() {
    insta::assert_json_snapshot!("openai_chat_complex", snapshot_payload(ChatProtocol::OpenAiChat));
}

#[test]
fn snapshot_openai_responses_wire_payload() {
    insta::assert_json_snapshot!("openai_responses_complex", snapshot_payload(ChatProtocol::OpenAiResponses));
}

#[test]
fn snapshot_anthropic_wire_payload() {
    insta::assert_json_snapshot!("anthropic_complex", snapshot_payload(ChatProtocol::Anthropic));
}

#[test]
fn snapshot_gemini_wire_payload() {
    insta::assert_json_snapshot!("gemini_complex", snapshot_payload(ChatProtocol::Gemini));
}
