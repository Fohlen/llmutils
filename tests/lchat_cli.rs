use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use httpmock::prelude::*;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel).display().to_string()
}

fn lchat_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lchat"));
    for var in ["LLMUTILS_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "LLMUTILS_BASE_URL", "OPENAI_BASE_URL", "ANTHROPIC_BASE_URL", "LLMUTILS_PROVIDER", "LLMUTILS_MODEL", "LLMUTILS_SYSTEM", "LLMUTILS_FLAGS"] {
        cmd.env_remove(var);
    }
    cmd
}

#[test]
fn streams_openai_chat_and_combines_stdin_with_args() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(POST)
            .path("/v1/chat/completions")
            .header("authorization", "Bearer sk-chat")
            .body_includes("diff line\\n\\nsummarize")
            .body_includes("\"include_usage\":true");
        then.status(200).header("content-type", "text/event-stream").body_from_file(testdata("chat/openai_chat_stream.sse"));
    });

    let mut child = lchat_cmd()
        .args(["-m", "gpt-4o-mini", "--base-url", &server.url("/v1"), "summarize"])
        .env("OPENAI_API_KEY", "sk-chat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"diff line").unwrap();
    let out = child.wait_with_output().unwrap();

    mock.assert_calls(1);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), fs::read_to_string(testdata("chat/openai_chat_stream.sse")).unwrap());
}

#[test]
fn supports_no_stream_responses_and_anthropic_passthrough() {
    let server = MockServer::start();
    let m_chat = server.mock(|when, then| {
        when.method(POST).path("/v1/chat/completions").body_includes("\"stream\":false");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("chat/openai_chat.json"));
    });
    let m_resp = server.mock(|when, then| {
        when.method(POST).path("/v1/responses");
        then.status(200).header("content-type", "text/event-stream").body_from_file(testdata("chat/openai_responses_stream.sse"));
    });
    let m_ant = server.mock(|when, then| {
        when.method(POST).path("/v1/messages").header("x-api-key", "sk-ant").header("anthropic-version", "2023-06-01");
        then.status(200).header("content-type", "text/event-stream").body_from_file(testdata("chat/anthropic_messages_stream.sse"));
    });

    let base_url = server.url("/v1");
    let o1 = lchat_cmd().args(["-m", "gpt-4o-mini", "--base-url", &base_url, "--no-stream", "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(o1.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o1.stdout), fs::read_to_string(testdata("chat/openai_chat.json")).unwrap());

    let o2 = lchat_cmd().args(["-p", "openai-responses", "-m", "gpt-4o", "--base-url", &base_url, "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(o2.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o2.stdout), fs::read_to_string(testdata("chat/openai_responses_stream.sse")).unwrap());

    let o3 = lchat_cmd().args(["-p", "anthropic", "-m", "claude-sonnet-4-5", "--base-url", &base_url, "hi"]).env("ANTHROPIC_API_KEY", "sk-ant").stdin(Stdio::null()).output().unwrap();
    assert_eq!(o3.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o3.stdout), fs::read_to_string(testdata("chat/anthropic_messages_stream.sse")).unwrap());

    m_chat.assert_calls(1);
    m_resp.assert_calls(1);
    m_ant.assert_calls(1);
}

#[test]
fn retries_429_and_enforces_dry_run_and_exit_codes() {
    static RL_HIT: AtomicUsize = AtomicUsize::new(0);
    RL_HIT.store(0, Ordering::SeqCst);
    let server = MockServer::start();
    let m429 = server.mock(|when, then| {
        when.method(POST).path("/retry/chat/completions").is_true(|_| RL_HIT.fetch_add(1, Ordering::SeqCst) == 0);
        then.status(429).header("Retry-After", "0").body("slow");
    });
    let m200 = server.mock(|when, then| {
        when.method(POST).path("/retry/chat/completions");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("chat/openai_chat.json"));
    });
    let m401 = server.mock(|when, then| {
        when.method(POST).path("/auth/chat/completions");
        then.status(401).body("denied");
    });

    let retried = lchat_cmd().args(["-m", "gpt-4o-mini", "--base-url", &server.url("/retry"), "--no-stream", "--retries", "2", "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(retried.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&retried.stdout), fs::read_to_string(testdata("chat/openai_chat.json")).unwrap());
    m429.assert_calls(1);
    m200.assert_calls(1);

    let auth_err = lchat_cmd().args(["-m", "gpt-4o-mini", "--base-url", &server.url("/auth"), "--retries", "2", "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(auth_err.status.code(), Some(3));
    m401.assert_calls(1);

    let dry = lchat_cmd().args(["-m", "gpt-4o-mini", "--dry-run", "hi"]).env("OPENAI_API_KEY", "sk-hide").stdin(Stdio::null()).output().unwrap();
    assert_eq!(dry.status.code(), Some(0));
    assert!(dry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&dry.stderr);
    assert!(stderr.contains("Authorization: [REDACTED]") && !stderr.contains("sk-hide"));
    assert_eq!(lchat_cmd().stdin(Stdio::null()).output().unwrap().status.code(), Some(2));
}

#[test]
fn pipes_lschema_into_lchat_request_across_all_protocols() {
    let schema = testdata("schemas/person.schema.json");
    let mut ls = Command::new(env!("CARGO_BIN_EXE_lschema")).arg(&schema).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    ls.stdin.take().unwrap().write_all(br#"{"input":"Alice is 30","store":false}"#).unwrap();
    let req_json = ls.wait_with_output().unwrap().stdout;

    let server = MockServer::start();
    let m_chat = server.mock(|when, then| {
        when.method(POST).path("/v1/chat/completions").body_includes("\"response_format\"").body_includes("\"json_schema\"");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("chat/openai_chat.json"));
    });
    let m_resp = server.mock(|when, then| {
        when.method(POST).path("/v1/responses").body_includes("\"store\":false").body_includes("\"name\":\"person\"");
        then.status(200).header("content-type", "text/event-stream").body_from_file(testdata("chat/openai_responses_stream.sse"));
    });
    let m_ant = server.mock(|when, then| {
        when.method(POST).path("/v1/messages").header("anthropic-beta", "structured-outputs-2025-11-13").body_includes("\"output_config\"");
        then.status(200).header("content-type", "text/event-stream").body_from_file(testdata("chat/anthropic_messages_stream.sse"));
    });

    let base_url = server.url("/v1");
    for args in [
        vec!["-m", "gpt-4o-mini", "--base-url", &base_url, "--request", "--no-stream"],
        vec!["-p", "openai-responses", "-m", "gpt-4o", "--base-url", &base_url, "--request"],
        vec!["-p", "anthropic", "-m", "claude-sonnet-4-5", "--base-url", &base_url, "--request"],
    ] {
        let mut child = lchat_cmd().args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(&req_json).unwrap();
        assert_eq!(child.wait_with_output().unwrap().status.code(), Some(0));
    }

    m_chat.assert_calls(1);
    m_resp.assert_calls(1);
    m_ant.assert_calls(1);
}
