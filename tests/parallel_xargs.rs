use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use httpmock::prelude::*;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata")
        .join(rel)
        .to_string_lossy()
        .into_owned()
}

fn load_jsonl_lines(limit: usize) -> Vec<String> {
    let raw = fs::read_to_string(testdata("sample_events_1000.jsonl")).unwrap();
    let lines: Vec<String> = raw.lines().take(limit).map(str::to_owned).collect();
    assert_eq!(lines.len(), limit, "expected at least {limit} JSONL lines");
    lines
}

fn run_xargs_p16(lines: &[String], args: &[&str]) -> std::process::Output {
    let mut payload = Vec::new();
    for line in lines {
        payload.extend_from_slice(line.as_bytes());
        payload.push(0);
    }
    let mut child = Command::new("xargs")
        .args(["-0", "-P", "16", "-n", "1"])
        .args(args)
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("LLMUTILS_FLAGS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = thread::spawn(move || stdin.write_all(&payload));
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    out
}

#[test]
fn xargs_p16_500_jsonl_events_with_shared_flags_and_429_retries() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    CALLS.store(0, Ordering::SeqCst);

    let lines = load_jsonl_lines(500);
    let server = MockServer::start();

    let rl_mock = server.mock(|when, then| {
        when.method(POST)
            .path("/v1/chat/completions")
            .matches(|_| CALLS.fetch_add(1, Ordering::Relaxed).is_multiple_of(5));
        then.status(429).header("retry-after", "0").body("rate limited");
    });
    let ok_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/chat/completions");
        then.status(200)
            .header("content-type", "application/json")
            .body_from_file(testdata("chat/openai_chat.json"));
    });

    let flags = std::env::temp_dir().join(format!("llmutils_xargs_{}.flags", std::process::id()));
    fs::write(
        &flags,
        format!("--base-url {}/v1\n--model gpt-4o\n--no-stream\n--retries 4\n", server.base_url()),
    )
    .unwrap();

    let out = run_xargs_p16(
        &lines,
        &[env!("CARGO_BIN_EXE_lchat"), "-K", flags.to_str().unwrap()],
    );
    let _ = fs::remove_file(&flags);

    assert_eq!(out.status.code(), Some(0), "xargs stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(out.stderr.is_empty(), "unexpected stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(rl_mock.hits() >= 100, "expected >= 100 429 retries, got {}", rl_mock.hits());
    ok_mock.assert_hits(500);
}

#[test]
fn embeds_1000_jsonl_lines_and_fans_out_ldecide_with_xargs_p16() {
    let all_lines = load_jsonl_lines(1000);
    let server = MockServer::start();

    let embed_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/embeddings").matches(|req| {
            req.body
                .as_ref()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok())
                .and_then(|v| v["input"].as_array().map(Vec::len))
                == Some(1000)
        });
        then.status(200)
            .header("content-type", "application/json")
            .body_from_file(testdata("embed/openai_embed.json"));
    });
    let decide_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/decisions");
        then.status(200)
            .header("content-type", "application/json")
            .body_from_file(testdata("decide/decision_response.json"));
    });

    let batch_input = fs::read(testdata("sample_events_1000.jsonl")).unwrap();
    let mut embed = Command::new(env!("CARGO_BIN_EXE_lembed"))
        .args(["-m", "text-embedding-3-small", "--lines", "--base-url", &server.url("/v1")])
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("LLMUTILS_FLAGS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = embed.stdin.take().unwrap();
    let writer = thread::spawn(move || stdin.write_all(&batch_input));
    let embed_out = embed.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert_eq!(embed_out.status.code(), Some(0), "lembed stderr: {}", String::from_utf8_lossy(&embed_out.stderr));
    embed_mock.assert_hits(1);

    let decide_out = run_xargs_p16(
        &all_lines[..200],
        &[
            env!("CARGO_BIN_EXE_ldecide"),
            "--predicate",
            "Is status_code >= 500?",
            "--base-url",
            &server.url("/v1"),
        ],
    );
    assert_eq!(decide_out.status.code(), Some(0), "ldecide stderr: {}", String::from_utf8_lossy(&decide_out.stderr));
    assert!(decide_out.stderr.is_empty(), "unexpected stderr: {}", String::from_utf8_lossy(&decide_out.stderr));
    decide_mock.assert_hits(200);
}
