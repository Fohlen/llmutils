use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

fn read_fixture(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn http_ok(content_type: &str, body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n{body}", body.len())
}

fn spawn_mock_server(responses: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut seen = Vec::new();
        for resp in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap();
            seen.push(String::from_utf8_lossy(&buf[..n]).into_owned());
            stream.write_all(resp.as_bytes()).unwrap();
        }
        seen
    });
    (format!("http://{addr}/v1"), handle)
}

fn lchat_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lchat"));
    for var in ["LCHAT_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "LCHAT_BASE_URL", "OPENAI_BASE_URL", "ANTHROPIC_BASE_URL", "LCHAT_PROVIDER", "LCHAT_MODEL", "LCHAT_SYSTEM"] {
        cmd.env_remove(var);
    }
    cmd
}

#[test]
fn streams_openai_chat_and_combines_stdin_with_args() {
    let sse = read_fixture("chat/openai_chat_stream.sse");
    let (base_url, handle) = spawn_mock_server(vec![http_ok("text/event-stream", &sse)]);

    let mut child = lchat_cmd()
        .args(["-m", "gpt-4o-mini", "--base-url", &base_url, "summarize"])
        .env("OPENAI_API_KEY", "sk-chat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"diff line").unwrap();
    let out = child.wait_with_output().unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), sse);
    let req = &handle.join().unwrap()[0];
    assert!(req.contains("POST /v1/chat/completions HTTP/1.1"));
    assert!(req.contains("diff line\\n\\nsummarize"));
    assert!(req.contains("\"include_usage\":true"));
}

#[test]
fn supports_no_stream_responses_and_anthropic_passthrough() {
    let chat_json = read_fixture("chat/openai_chat.json");
    let resp_sse = read_fixture("chat/openai_responses_stream.sse");
    let ant_sse = read_fixture("chat/anthropic_messages_stream.sse");
    let (base_url, handle) = spawn_mock_server(vec![
        http_ok("application/json", &chat_json),
        http_ok("text/event-stream", &resp_sse),
        http_ok("text/event-stream", &ant_sse),
    ]);

    let o1 = lchat_cmd().args(["-m", "gpt-4o-mini", "--base-url", &base_url, "--no-stream", "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(o1.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o1.stdout), chat_json);

    let o2 = lchat_cmd().args(["-p", "openai-responses", "-m", "gpt-4o", "--base-url", &base_url, "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(o2.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o2.stdout), resp_sse);

    let o3 = lchat_cmd().args(["-p", "anthropic", "-m", "claude-sonnet-4-5", "--base-url", &base_url, "hi"]).env("ANTHROPIC_API_KEY", "sk-ant").stdin(Stdio::null()).output().unwrap();
    assert_eq!(o3.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o3.stdout), ant_sse);

    let reqs = handle.join().unwrap();
    assert!(reqs[0].contains("\"stream\":false"));
    assert!(reqs[1].contains("POST /v1/responses HTTP/1.1"));
    assert!(reqs[2].contains("POST /v1/messages HTTP/1.1"));
    assert!(reqs[2].to_ascii_lowercase().contains("x-api-key: sk-ant"));
}

#[test]
fn retries_429_and_enforces_dry_run_and_exit_codes() {
    let rate_limit = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 4\r\n\r\nslow".to_owned();
    let chat_json = read_fixture("chat/openai_chat.json");
    let unauth = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 4\r\n\r\ndenied".to_owned();
    let (base_url, handle) = spawn_mock_server(vec![rate_limit, http_ok("application/json", &chat_json), unauth]);

    let retried = lchat_cmd().args(["-m", "gpt-4o-mini", "--base-url", &base_url, "--no-stream", "--retries", "2", "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(retried.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&retried.stdout), chat_json);

    let auth_err = lchat_cmd().args(["-m", "gpt-4o-mini", "--base-url", &base_url, "--retries", "2", "hi"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(auth_err.status.code(), Some(3));
    assert_eq!(handle.join().unwrap().len(), 3);

    let dry = lchat_cmd().args(["-m", "gpt-4o-mini", "--dry-run", "hi"]).env("OPENAI_API_KEY", "sk-hide").stdin(Stdio::null()).output().unwrap();
    assert_eq!(dry.status.code(), Some(0));
    assert!(dry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&dry.stderr);
    assert!(stderr.contains("Authorization: [REDACTED]"));
    assert!(!stderr.contains("sk-hide"));

    assert_eq!(lchat_cmd().stdin(Stdio::null()).output().unwrap().status.code(), Some(2));
}
