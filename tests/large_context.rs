use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::thread;

use httpmock::prelude::*;

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn concat_codebase() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&root.join("src"), &mut files);
    collect_rs_files(&root.join("tests"), &mut files);
    assert!(files.len() >= 20, "expected >= 20 .rs files, found {}", files.len());

    let mut buf = String::new();
    for file in files {
        buf.push_str(&fs::read_to_string(&file).unwrap());
        buf.push('\n');
    }
    buf
}

fn fixture(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel).to_string_lossy().into_owned()
}

fn spawn_piped(bin: &str, args: &[&str], stdin: Stdio) -> std::process::Child {
    Command::new(bin)
        .args(args)
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("LLMUTILS_FLAGS")
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn pipe_to_cmd(bin: &str, args: &[&str], input: Vec<u8>) -> Output {
    let mut child = spawn_piped(bin, args, Stdio::piped());
    let mut stdin = child.stdin.take().unwrap();
    let writer = thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    output
}

fn run_full_pipeline(base_url: &str, schema: &str, input: Vec<u8>) -> Output {
    let mut lmsg = spawn_piped(env!("CARGO_BIN_EXE_lmsg"), &[], Stdio::piped());
    let mut lschema = spawn_piped(env!("CARGO_BIN_EXE_lschema"), &[schema], Stdio::from(lmsg.stdout.take().unwrap()));
    let mut lchat = spawn_piped(
        env!("CARGO_BIN_EXE_lchat"),
        &["--request", "--no-stream", "-m", "gpt-4o", "--base-url", base_url],
        Stdio::from(lschema.stdout.take().unwrap()),
    );
    let ltext = spawn_piped(env!("CARGO_BIN_EXE_ltext"), &[], Stdio::from(lchat.stdout.take().unwrap()));

    let mut stdin = lmsg.stdin.take().unwrap();
    let writer = thread::spawn(move || stdin.write_all(&input));
    let out = ltext.wait_with_output().unwrap();
    for (name, child) in [("lchat", lchat), ("lschema", lschema), ("lmsg", lmsg)] {
        let res = child.wait_with_output().unwrap();
        assert_eq!(res.status.code(), Some(0), "{name} stderr: {}", String::from_utf8_lossy(&res.stderr));
    }
    writer.join().unwrap().unwrap();
    out
}

#[test]
fn pipes_entire_rs_codebase_concurrently_across_transports() {
    let codebase = Arc::new(concat_codebase());
    assert!(codebase.len() > 100_000, "codebase unexpectedly small: {}", codebase.len());

    let server = MockServer::start();
    let base_url = format!("{}/v1", server.base_url());
    let schema = fixture("examples/schemas/rust_review.schema.json");

    let chat_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/chat/completions").matches(|req| req.body.as_ref().is_some_and(|b| b.len() > 150_000));
        then.status(200).header("content-type", "application/json").body_from_file(fixture("tests/testdata/chat/openai_chat.json"));
    });
    let embed_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/embeddings").matches(|req| req.body.as_ref().is_some_and(|b| b.len() > 150_000));
        then.status(200).header("content-type", "application/json").body_from_file(fixture("tests/testdata/embed/openai_embed.json"));
    });
    let decide_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/decisions").matches(|req| req.body.as_ref().is_some_and(|b| b.len() > 150_000));
        then.status(200).header("content-type", "application/json").body_from_file(fixture("tests/testdata/decide/decision_response.json"));
    });

    let mut handles = Vec::new();
    for i in 0..8 {
        let code = Arc::clone(&codebase);
        let url = base_url.clone();
        let sch = schema.clone();
        handles.push(thread::spawn(move || {
            let out = match i % 3 {
                0 => run_full_pipeline(&url, &sch, code.as_bytes().to_vec()),
                1 => pipe_to_cmd(
                    env!("CARGO_BIN_EXE_lembed"),
                    &["-m", "text-embedding-3-small", "--base-url", &url],
                    code.as_bytes().to_vec(),
                ),
                _ => pipe_to_cmd(
                    env!("CARGO_BIN_EXE_ldecide"),
                    &["--predicate", "has tests?", "--base-url", &url],
                    code.as_bytes().to_vec(),
                ),
            };
            assert_eq!(out.status.code(), Some(0), "worker {i} failed: {}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "worker {i} stderr: {}", String::from_utf8_lossy(&out.stderr));
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    chat_mock.assert_hits(3);
    embed_mock.assert_hits(3);
    decide_mock.assert_hits(2);
}

#[test]
fn pipes_multi_megabyte_codebase_concurrently_without_truncation() {
    let multi = Arc::new(concat_codebase().repeat(12)); // ~2.3 MiB of real Rust source
    assert!(multi.len() > 2_000_000, "expected > 2 MiB payload, got {}", multi.len());

    // 1. Exact byte-for-byte integrity via --dry-run
    let dry = pipe_to_cmd(env!("CARGO_BIN_EXE_lchat"), &["--dry-run", "-m", "gpt-4o"], multi.as_bytes().to_vec());
    assert_eq!(dry.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&dry.stderr));
    let stderr = String::from_utf8_lossy(&dry.stderr);
    let body = stderr.split("\n\n").nth(1).expect("dry-run JSON body");
    let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(parsed["messages"][0]["content"].as_str().unwrap(), multi.trim_end());

    // 2. Concurrent multi-MiB full pipeline over real HTTP
    let server = MockServer::start();
    let base_url = format!("{}/v1", server.base_url());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let schema = root.join("examples/schemas/rust_review.schema.json").to_string_lossy().into_owned();
    let mock = server.mock(|when, then| {
        when.method(POST)
            .path("/v1/chat/completions")
            .matches(|req| req.body.as_ref().is_some_and(|b| b.len() > 2_000_000));
        then.status(200)
            .header("content-type", "application/json")
            .body_from_file(root.join("tests/testdata/chat/openai_chat.json").to_str().unwrap());
    });

    let handles: Vec<_> = (0..4)
        .map(|_| {
            let payload = Arc::clone(&multi);
            let url = base_url.clone();
            let sch = schema.clone();
            thread::spawn(move || {
                let out = run_full_pipeline(&url, &sch, payload.as_bytes().to_vec());
                assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
                assert!(out.stderr.is_empty());
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    mock.assert_hits(4);
}
