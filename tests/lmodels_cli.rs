use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use httpmock::prelude::*;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel).display().to_string()
}

fn lmodels_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lmodels"));
    for var in ["LLMUTILS_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "LLMUTILS_BASE_URL", "OPENAI_BASE_URL", "ANTHROPIC_BASE_URL", "LLMUTILS_PROVIDER", "LLMUTILS_FLAGS"] {
        cmd.env_remove(var);
    }
    cmd
}

#[test]
fn lists_openai_models_and_supports_openai_base_url() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/v1/models").header("authorization", "Bearer sk-test-123");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("models/openai.json"));
    });

    let out = lmodels_cmd()
        .env("OPENAI_BASE_URL", server.url("/v1"))
        .env("OPENAI_API_KEY", "sk-test-123")
        .output()
        .unwrap();

    mock.assert_calls(1);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "gpt-4o\ngpt-4o-mini\n");
}

#[test]
fn lists_anthropic_models_and_raw_passthrough() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET)
            .path("/v1/models")
            .header("x-api-key", "sk-ant-999")
            .header("anthropic-version", "2023-06-01");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("models/anthropic.json"));
    });

    let out = lmodels_cmd()
        .args(["-p", "anthropic", "--base-url", &server.url("/v1"), "--raw"])
        .env("ANTHROPIC_API_KEY", "sk-ant-999")
        .output()
        .unwrap();

    mock.assert_calls(1);
    assert_eq!(out.status.code(), Some(0));
    let expected = fs::read_to_string(testdata("models/anthropic.json")).unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected.trim());
}

#[test]
fn retries_transient_503_and_respects_retry_after() {
    static FIRST_HIT: AtomicUsize = AtomicUsize::new(0);
    FIRST_HIT.store(0, Ordering::SeqCst);
    let server = MockServer::start();
    let m503 = server.mock(|when, then| {
        when.method(GET).path("/v1/models").is_true(|_| FIRST_HIT.fetch_add(1, Ordering::SeqCst) == 0);
        then.status(503).header("Retry-After", "0").body("busy");
    });
    let m200 = server.mock(|when, then| {
        when.method(GET).path("/v1/models");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("models/retry_ok.json"));
    });

    let out = lmodels_cmd()
        .args(["--base-url", &server.url("/v1"), "--retries", "2"])
        .env("OPENAI_API_KEY", "sk-retry")
        .output()
        .unwrap();

    m503.assert_calls(1);
    m200.assert_calls(1);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "llama3.2\n");
}

#[test]
fn fails_fast_on_401_and_redacts_dry_run() {
    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/v1/models");
        then.status(401).body("bad key");
    });

    let out = lmodels_cmd()
        .args(["--base-url", &server.url("/v1"), "--retries", "3"])
        .env("OPENAI_API_KEY", "sk-bad")
        .output()
        .unwrap();
    mock.assert_calls(1);
    assert_eq!(out.status.code(), Some(3));

    let dry = lmodels_cmd().args(["--dry-run"]).env("OPENAI_API_KEY", "sk-super-secret").output().unwrap();
    assert_eq!(dry.status.code(), Some(0));
    assert!(dry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&dry.stderr);
    assert!(stderr.contains("Authorization: [REDACTED]") && !stderr.contains("sk-super-secret"));
}

#[test]
fn exits_with_usage_and_auth_codes_and_allows_public_models() {
    assert_eq!(lmodels_cmd().args(["--api-key-env", "MISSING_KEY"]).output().unwrap().status.code(), Some(3));
    assert_eq!(lmodels_cmd().arg("--nope").output().unwrap().status.code(), Some(2));

    let server = MockServer::start();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/v1/models");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("models/public.json"));
    });

    let ok = lmodels_cmd().args(["--base-url", &server.url("/v1")]).output().unwrap();
    mock.assert_calls(1);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&ok.stdout), "public-model\n");
}
