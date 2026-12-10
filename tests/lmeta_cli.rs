use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn read_fixture(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn run_lmeta(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lmeta"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn extracts_meta_from_sse_fixtures() {
    let chat = run_lmeta(&[], &read_fixture("chat/openai_chat_stream.sse"));
    assert_eq!(chat.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&chat.stdout).unwrap();
    assert_eq!(v["id"], "chatcmpl-1");
    assert_eq!(v["model"], "gpt-4o-mini");
    assert_eq!(v["finish_reason"], "stop");
    assert_eq!(v["usage"]["total_tokens"], 7);

    let resp = run_lmeta(&[], &read_fixture("chat/openai_responses_stream.sse"));
    assert_eq!(resp.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&resp.stdout).unwrap();
    assert_eq!(v["id"], "resp_1");
    assert_eq!(v["finish_reason"], "completed");
    assert_eq!(v["usage"]["input_tokens"], 4);

    let ant = run_lmeta(&[], &read_fixture("chat/anthropic_messages_stream.sse"));
    assert_eq!(ant.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&ant.stdout).unwrap();
    assert_eq!(v["id"], "msg_1");
    assert_eq!(v["model"], "claude-sonnet-4-5");
    assert_eq!(v["usage"]["input_tokens"], 10);
}

#[test]
fn extracts_meta_from_json_fixtures() {
    let chat = run_lmeta(&[], &read_fixture("chat/openai_chat.json"));
    let v: Value = serde_json::from_slice(&chat.stdout).unwrap();
    assert_eq!(v["id"], "chatcmpl-2");
    assert_eq!(v["finish_reason"], "stop");

    let resp = run_lmeta(&[], &read_fixture("chat/openai_responses.json"));
    let v: Value = serde_json::from_slice(&resp.stdout).unwrap();
    assert_eq!(v["id"], "resp_2");
    assert_eq!(v["model"], "gpt-4o");
    assert_eq!(v["finish_reason"], "completed");

    let ant = run_lmeta(&["--pretty-print"], &read_fixture("chat/anthropic_messages.json"));
    assert_eq!(ant.status.code(), Some(0));
    let raw = String::from_utf8_lossy(&ant.stdout);
    assert!(raw.contains('\n') && raw.contains("  \"id\""));
    let v: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["finish_reason"], "end_turn");
    assert_eq!(v["usage"]["output_tokens"], 6);
}

#[test]
fn handles_invalid_json_and_bad_flags() {
    assert_eq!(run_lmeta(&[], "{broken").status.code(), Some(1));
    assert_eq!(run_lmeta(&["--nope"], "").status.code(), Some(2));
}
