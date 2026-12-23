use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use httpmock::prelude::*;
use llmutils::config::EXIT_TRANSIENT;
use llmutils::http::HttpClient;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel).display().to_string()
}

fn lchat_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lchat"));
    for var in ["LLMUTILS_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "LLMUTILS_BASE_URL", "OPENAI_BASE_URL", "ANTHROPIC_BASE_URL", "LLMUTILS_PROVIDER", "LLMUTILS_MODEL", "LLMUTILS_FLAGS"] {
        cmd.env_remove(var);
    }
    cmd
}

#[test]
fn timeout_returns_exit_code_5_without_hanging() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(POST).path("/v1/chat/completions");
        then.status(200)
            .delay(Duration::from_millis(2500))
            .body_from_file(testdata("chat/openai_chat.json"));
    });

    let out = lchat_cmd()
        .args(["-m", "gpt-4o", "--base-url", &server.url("/v1"), "--timeout", "1", "--retries", "0", "hi"])
        .stdin(Stdio::null())
        .output()
        .unwrap();

    mock.assert_calls(1);
    assert_eq!(out.status.code(), Some(5), "stderr: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn exhausts_retries_on_529_and_exits_4() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(POST)
            .path("/v1/messages")
            .header("x-api-key", "sk-ant")
            .header("anthropic-version", "2023-06-01");
        then.status(529).header("Retry-After", "0").body("overloaded");
    });

    let out = lchat_cmd()
        .args(["-p", "anthropic", "-m", "claude-sonnet-4-5", "--base-url", &server.url("/v1"), "--retries", "1", "hi"])
        .env("ANTHROPIC_API_KEY", "sk-ant")
        .stdin(Stdio::null())
        .output()
        .unwrap();

    mock.assert_calls(2);
    assert_eq!(out.status.code(), Some(4));
}

#[test]
fn fails_fast_on_400_403_404_422_and_preserves_long_error_body() {
    let server = MockServer::start();
    let long_err = format!(r#"{{"error":"{}"}}"#, "x".repeat(400));

    for (status, expected_code) in [(400u16, 1), (403, 3), (404, 1), (422, 1)] {
        let path = format!("/s{status}/chat/completions");
        let mock = server.mock(|when, then| {
            when.method(POST).path(&path).header("content-type", "application/json");
            then.status(status).body(&long_err);
        });

        let out = lchat_cmd()
            .args(["-m", "gpt-4o", "--base-url", &server.url(format!("/s{status}")), "--retries", "3", "hi"])
            .stdin(Stdio::null())
            .output()
            .unwrap();

        mock.assert_calls(1);
        assert_eq!(out.status.code(), Some(expected_code), "status {status}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.len() > 350, "error body was truncated too early: {}", stderr.len());
    }
}

#[test]
fn mid_stream_disconnect_fails_immediately_without_retrying() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_srv = Arc::clone(&attempts);

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        attempts_srv.fetch_add(1, Ordering::SeqCst);
        let mut req_buf = [0u8; 1024];
        let _ = stream.read(&mut req_buf);
        // Send HTTP 200 + 10 bytes of chunked SSE, then abruptly drop before the 0-length terminator.
        let partial = concat!(
            "HTTP/1.1 200 OK\r\n",
            "Content-Type: text/event-stream\r\n",
            "Transfer-Encoding: chunked\r\n",
            "\r\n",
            "a\r\n",
            "data: hi!!\r\n",
        );
        stream.write_all(partial.as_bytes()).unwrap();
        stream.flush().unwrap();
        drop(stream);
    });

    let mut out = Vec::new();
    let err = HttpClient::new(5, 3, false)
        .post_json_stream(&format!("http://{addr}/v1/chat/completions"), &[], r#"{"stream":true}"#, &mut out)
        .expect_err("mid-stream disconnect must fail");

    server.join().unwrap();
    assert_eq!(err.code, EXIT_TRANSIENT);
    assert_eq!(out, b"data: hi!!");
    assert_eq!(attempts.load(Ordering::SeqCst), 1, "must not retry after bytes were written");
}
