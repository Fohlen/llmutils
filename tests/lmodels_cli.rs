use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::thread;

fn spawn_mock_server(responses: Vec<&'static str>) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut seen = Vec::new();
        for resp in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            seen.push(String::from_utf8_lossy(&buf[..n]).into_owned());
            stream.write_all(resp.as_bytes()).unwrap();
        }
        seen
    });
    (format!("http://{addr}/v1"), handle)
}

fn lmodels_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lmodels"));
    cmd.env_remove("LCHAT_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("LCHAT_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("ANTHROPIC_BASE_URL")
        .env_remove("LCHAT_PROVIDER");
    cmd
}

#[test]
fn lists_openai_models_and_supports_openai_base_url() {
    let body = r#"{"object":"list","data":[{"id":"gpt-4o"},{"id":"gpt-4o-mini"}]}"#;
    let resp = Box::leak(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_boxed_str());
    let (base_url, handle) = spawn_mock_server(vec![resp]);

    let out = lmodels_cmd()
        .env("OPENAI_BASE_URL", &base_url)
        .env("OPENAI_API_KEY", "sk-test-123")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "gpt-4o\ngpt-4o-mini\n");
    let reqs = handle.join().unwrap();
    assert!(reqs[0].contains("GET /v1/models HTTP/1.1"));
    assert!(reqs[0].to_ascii_lowercase().contains("authorization: bearer sk-test-123"));
}

#[test]
fn lists_anthropic_models_and_raw_passthrough() {
    let body = r#"{"data":[{"type":"model","id":"claude-sonnet-4-5"}],"has_more":false}"#;
    let resp = Box::leak(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_boxed_str());
    let (base_url, handle) = spawn_mock_server(vec![resp]);

    let out = lmodels_cmd()
        .args(["-p", "anthropic", "--base-url", &base_url, "--raw"])
        .env("ANTHROPIC_API_KEY", "sk-ant-999")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), body);
    let reqs = handle.join().unwrap();
    let lower = reqs[0].to_ascii_lowercase();
    assert!(lower.contains("x-api-key: sk-ant-999"));
    assert!(lower.contains("anthropic-version: 2023-06-01"));
}

#[test]
fn retries_transient_503_and_respects_retry_after() {
    let retry_resp = "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 4\r\n\r\nbusy";
    let ok_body = r#"{"data":[{"id":"llama3.2"}]}"#;
    let ok_resp = Box::leak(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{ok_body}", ok_body.len()).into_boxed_str());
    let (base_url, handle) = spawn_mock_server(vec![retry_resp, ok_resp]);

    let out = lmodels_cmd()
        .args(["--base-url", &base_url, "--retries", "2"])
        .env("OPENAI_API_KEY", "sk-retry")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "llama3.2\n");
    assert_eq!(handle.join().unwrap().len(), 2);
}

#[test]
fn fails_fast_on_401_and_redacts_dry_run() {
    let unauth = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 7\r\n\r\nbad key";
    let (base_url, handle) = spawn_mock_server(vec![unauth]);

    let out = lmodels_cmd()
        .args(["--base-url", &base_url, "--retries", "3"])
        .env("OPENAI_API_KEY", "sk-bad")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(handle.join().unwrap().len(), 1);

    let dry = lmodels_cmd()
        .args(["--dry-run"])
        .env("OPENAI_API_KEY", "sk-super-secret")
        .output()
        .unwrap();
    assert_eq!(dry.status.code(), Some(0));
    assert!(dry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&dry.stderr);
    assert!(stderr.contains("Authorization: [REDACTED]"));
    assert!(!stderr.contains("sk-super-secret"));
}

#[test]
fn exits_with_usage_and_auth_codes_and_allows_public_models() {
    let missing_explicit = lmodels_cmd().args(["--api-key-env", "MISSING_KEY"]).output().unwrap();
    assert_eq!(missing_explicit.status.code(), Some(3));

    let bad_flag = lmodels_cmd().arg("--nope").output().unwrap();
    assert_eq!(bad_flag.status.code(), Some(2));

    let body = r#"{"data":[{"id":"public-model"}]}"#;
    let resp = Box::leak(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_boxed_str());
    let (base_url, handle) = spawn_mock_server(vec![resp]);
    let ok = lmodels_cmd().args(["--base-url", &base_url]).output().unwrap();
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&ok.stdout), "public-model\n");
    assert!(!handle.join().unwrap()[0].to_ascii_lowercase().contains("authorization:"));
}
