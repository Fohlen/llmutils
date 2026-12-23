use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use httpmock::prelude::*;
use serde_json::json;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel).display().to_string()
}

fn lembed_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lembed"));
    for var in ["LLMUTILS_API_KEY", "OPENAI_API_KEY", "LLMUTILS_BASE_URL", "OPENAI_BASE_URL", "LLMUTILS_MODEL", "LEMBED_MODEL", "LLMUTILS_FLAGS"] {
        cmd.env_remove(var);
    }
    cmd
}

#[test]
fn embeds_single_and_batch_lines_with_raw_passthrough() {
    let server = MockServer::start();
    let m_single = server.mock(|when, then| {
        when.method(POST)
            .path("/v1/embeddings")
            .header("authorization", "Bearer sk-emb")
            .json_body(json!({ "model": "text-embedding-3-small", "input": "hello world", "dimensions": 256 }));
        then.status(200).header("content-type", "application/json").body_from_file(testdata("embed/openai_embed.json"));
    });
    let m_batch = server.mock(|when, then| {
        when.method(POST)
            .path("/v1/embeddings")
            .json_body(json!({ "model": "text-embedding-3-small", "input": ["first line", "second line"], "encoding_format": "float" }));
        then.status(200).header("content-type", "application/json").body_from_file(testdata("embed/openai_embed.json"));
    });

    let expected = fs::read_to_string(testdata("embed/openai_embed.json")).unwrap();
    let single = lembed_cmd()
        .args(["-m", "text-embedding-3-small", "--base-url", &server.url("/v1"), "--dimensions", "256", "hello world"])
        .env("OPENAI_API_KEY", "sk-emb")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(single.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&single.stdout), expected);

    let mut batch_child = lembed_cmd()
        .args(["-m", "text-embedding-3-small", "--base-url", &server.url("/v1"), "--lines", "--encoding-format", "float"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    batch_child.stdin.take().unwrap().write_all(b"first line\n\nsecond line\n").unwrap();
    assert_eq!(batch_child.wait_with_output().unwrap().status.code(), Some(0));

    m_single.assert_calls(1);
    m_batch.assert_calls(1);
}

#[test]
fn supports_dry_run_redaction_and_usage_errors() {
    let dry = lembed_cmd()
        .args(["-m", "text-embedding-3-small", "--dry-run", "hi"])
        .env("OPENAI_API_KEY", "sk-secret-emb")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(dry.status.code(), Some(0));
    assert!(dry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&dry.stderr);
    assert!(stderr.contains("Authorization: [REDACTED]") && !stderr.contains("sk-secret-emb"));
    assert_eq!(lembed_cmd().stdin(Stdio::null()).output().unwrap().status.code(), Some(2));
}
