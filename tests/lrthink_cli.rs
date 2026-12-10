use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn read_fixture(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn run_lrthink(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lrthink"))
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
fn extracts_thinking_from_all_sse_fixtures() {
    let cases = [
        ("think/openai_chat_think.sse", "First, check bounds.\n"),
        ("think/openai_responses_think.sse", "Plan A\n"),
        ("think/anthropic_think.sse", "Thinking deeply\n"),
    ];
    for (fixture, expected) in cases {
        let out = run_lrthink(&[], &read_fixture(fixture));
        assert_eq!(out.status.code(), Some(0), "failed for {fixture}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "mismatch for {fixture}");
    }
}

#[test]
fn extracts_thinking_from_all_json_fixtures() {
    let cases = [
        ("think/openai_chat_think.json", "Consider edge cases.\n"),
        ("think/openai_responses_think.json", "Summarized thought\n"),
        ("chat/anthropic_messages.json", "Step 1: greet politely.\n"),
    ];
    for (fixture, expected) in cases {
        let out = run_lrthink(&[], &read_fixture(fixture));
        assert_eq!(out.status.code(), Some(0), "failed for {fixture}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "mismatch for {fixture}");
    }
}

#[test]
fn supports_no_newline_empty_thinking_and_errors() {
    let out = run_lrthink(&["-n"], &read_fixture("think/anthropic_think.sse"));
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Thinking deeply");

    let empty = run_lrthink(&[], &read_fixture("chat/openai_chat.json"));
    assert_eq!(empty.status.code(), Some(0));
    assert!(empty.stdout.is_empty());

    assert_eq!(run_lrthink(&["--nope"], "").status.code(), Some(2));
}
