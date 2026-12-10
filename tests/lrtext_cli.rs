use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn read_fixture(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn run_lrtext(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lrtext"))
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
fn extracts_text_from_all_sse_fixtures() {
    let cases = [
        ("chat/openai_chat_stream.sse", "Hello world\n"),
        ("chat/openai_responses_stream.sse", "Hi\n"),
        ("chat/anthropic_messages_stream.sse", "Bonjour\n"),
    ];
    for (fixture, expected) in cases {
        let out = run_lrtext(&[], &read_fixture(fixture));
        assert_eq!(out.status.code(), Some(0), "failed for {fixture}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "mismatch for {fixture}");
    }
}

#[test]
fn extracts_text_from_all_json_fixtures() {
    let cases = [
        ("chat/openai_chat.json", "Hello world\n"),
        ("chat/openai_responses.json", "Hi from responses\n"),
        ("chat/anthropic_messages.json", "Bonjour monde\n"),
    ];
    for (fixture, expected) in cases {
        let out = run_lrtext(&[], &read_fixture(fixture));
        assert_eq!(out.status.code(), Some(0), "failed for {fixture}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "mismatch for {fixture}");
    }
}

#[test]
fn supports_no_newline_and_handles_errors() {
    let out = run_lrtext(&["-n"], &read_fixture("chat/openai_chat_stream.sse"));
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Hello world");

    let bad_json = run_lrtext(&[], "{not json");
    assert_eq!(bad_json.status.code(), Some(1));

    let bad_flag = run_lrtext(&["--nope"], "");
    assert_eq!(bad_flag.status.code(), Some(2));
}
