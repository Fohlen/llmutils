use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn fixture_path(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel).display().to_string()
}

fn pipe_cmd(bin: &str, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn ltools_compiles_definitions_and_results_across_all_protocols() {
    let tool_file = fixture_path("tools/weather_tool.json");
    let req = pipe_cmd(
        env!("CARGO_BIN_EXE_ltools"),
        &[&tool_file, "--call", "call_1", "get_weather", r#"{"city":"Berlin"}"#, "--result", "call_1", "18C sunny"],
        b"What is the weather in Berlin?",
    );
    assert_eq!(req.status.code(), Some(0));

    let chat = pipe_cmd(env!("CARGO_BIN_EXE_lchat"), &["--request", "--dry-run", "-m", "gpt-4o"], &req.stdout);
    assert_eq!(chat.status.code(), Some(0));
    let chat_err = String::from_utf8_lossy(&chat.stderr);
    assert!(chat_err.contains("\"tool_calls\"") && chat_err.contains("\"tool_call_id\":\"call_1\""));

    let resp = pipe_cmd(env!("CARGO_BIN_EXE_lchat"), &["--request", "--dry-run", "-p", "openai-responses", "-m", "gpt-4o"], &req.stdout);
    assert_eq!(resp.status.code(), Some(0));
    let resp_err = String::from_utf8_lossy(&resp.stderr);
    assert!(resp_err.contains("\"function_call\"") && resp_err.contains("\"function_call_output\""));

    let ant = pipe_cmd(env!("CARGO_BIN_EXE_lchat"), &["--request", "--dry-run", "-p", "anthropic", "-m", "claude-sonnet-4-5"], &req.stdout);
    assert_eq!(ant.status.code(), Some(0));
    let ant_err = String::from_utf8_lossy(&ant.stderr);
    assert!(ant_err.contains("\"input_schema\"") && ant_err.contains("\"tool_use\"") && ant_err.contains("\"tool_result\""));
}

#[test]
fn lcalls_extracts_calls_from_all_json_and_sse_fixtures() {
    let fixtures = [
        "tools/openai_chat_call.json",
        "tools/openai_chat_call.sse",
        "tools/openai_responses_call.json",
        "tools/openai_responses_call.sse",
        "tools/anthropic_call.json",
        "tools/anthropic_call.sse",
    ];
    for rel in fixtures {
        let raw = fs::read_to_string(fixture_path(rel)).unwrap();
        let out = pipe_cmd(env!("CARGO_BIN_EXE_lcalls"), &[], raw.as_bytes());
        assert_eq!(out.status.code(), Some(0), "failed for {rel}");
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["call_id"], "call_1", "call_id mismatch for {rel}");
        assert_eq!(v["name"], "get_weather", "name mismatch for {rel}");
        assert_eq!(v["arguments"]["city"], "Berlin", "args mismatch for {rel}");
    }
}
