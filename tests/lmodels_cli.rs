use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::thread;

fn read_fixture(rel_path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel_path);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn http_ok_json(body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())
}

fn spawn_mock_server(responses: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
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
    cmd.env_remove("LLMUTILS_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("ANTHROPIC_BASE_URL")
        .env_remove("LLMUTILS_PROVIDER")
        .env_remove("LLMUTILS_FLAGS");
    cmd
}

#[test]
fn lists_openai_models_and_supports_openai_base_url() {
    let body = read_fixture("models/openai.json");
    let (base_url, handle) = spawn_mock_server(vec![http_ok_json(&body)]);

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
    let body = read_fixture("models/anthropic.json");
    let (base_url, handle) = spawn_mock_server(vec![http_ok_json(&body)]);

    let out = lmodels_cmd()
        .args(["-p", "anthropic", "--base-url", &base_url, "--raw"])
        .env("ANTHROPIC_API_KEY", "sk-ant-999")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), body.trim());
    let reqs = handle.join().unwrap();
    let lower = reqs[0].to_ascii_lowercase();
    assert!(lower.contains("x-api-key: sk-ant-999"));
    assert!(lower.contains("anthropic-version: 2023-06-01"));
}

#[test]
fn retries_transient_503_and_respects_retry_after() {
    let retry_resp = "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 4\r\n\r\nbusy".to_owned();
    let ok_body = read_fixture("models/retry_ok.json");
    let (base_url, handle) = spawn_mock_server(vec![retry_resp, http_ok_json(&ok_body)]);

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
    let unauth = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 7\r\n\r\nbad key".to_owned();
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

    let body = read_fixture("models/public.json");
    let (base_url, handle) = spawn_mock_server(vec![http_ok_json(&body)]);
    let ok = lmodels_cmd().args(["--base-url", &base_url]).output().unwrap();
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&ok.stdout), "public-model\n");
    assert!(!handle.join().unwrap()[0].to_ascii_lowercase().contains("authorization:"));
}
