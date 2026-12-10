use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;

use serde_json::Value;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata")
        .join(rel)
        .to_string_lossy()
        .into_owned()
}

fn pipe_bytes(bin: &str, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(bin)
        .args(args)
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("LLMUTILS_FLAGS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let payload = input.to_vec();
    let mut stdin = child.stdin.take().unwrap();
    let writer = thread::spawn(move || stdin.write_all(&payload));
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    out
}

fn dry_run_json(out: &Output) -> Value {
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let stderr = String::from_utf8_lossy(&out.stderr);
    let body = stderr.split("\n\n").nth(1).expect("expected dry-run JSON body");
    serde_json::from_str(body).expect("valid dry-run JSON")
}

#[test]
fn preserves_full_200_trap_suite_verbatim_across_stdin_and_pipelines() {
    let suite = fs::read_to_string(testdata("shell_quoting_expansion_test_suite.txt")).unwrap();
    assert!(suite.contains("[200] [UltimateTrap]"));

    let checks: &[(&str, &[&str], &str)] = &[
        (env!("CARGO_BIN_EXE_lchat"), &["--dry-run", "-m", "gpt-4o"], "/messages/0/content"),
        (env!("CARGO_BIN_EXE_lchat"), &["--dry-run", "-p", "openai-responses", "-m", "gpt-4o"], "/input"),
        (env!("CARGO_BIN_EXE_lchat"), &["--dry-run", "-p", "anthropic", "-m", "claude-sonnet-4-5"], "/messages/0/content"),
        (env!("CARGO_BIN_EXE_lembed"), &["--dry-run", "-m", "text-embedding-3-small"], "/input"),
        (env!("CARGO_BIN_EXE_ldecide"), &["--dry-run", "--predicate", "safe?"], "/input"),
    ];
    for (bin, args, ptr) in checks {
        let v = dry_run_json(&pipe_bytes(bin, args, suite.as_bytes()));
        assert_eq!(v.pointer(ptr).and_then(Value::as_str), Some(suite.as_str()), "{bin} altered suite");
    }

    // Full Open Responses pipeline: lmsg | lschema | lchat --request (OpenAI Chat & Anthropic)
    let schema = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/schemas/rust_review.schema.json")
        .to_string_lossy()
        .into_owned();
    let msg_out = pipe_bytes(env!("CARGO_BIN_EXE_lmsg"), &[], suite.as_bytes());
    assert_eq!(msg_out.status.code(), Some(0));
    let sch_out = pipe_bytes(env!("CARGO_BIN_EXE_lschema"), &[&schema], &msg_out.stdout);
    assert_eq!(sch_out.status.code(), Some(0));

    for (proto, model) in [("openai-chat", "gpt-4o"), ("anthropic", "claude-sonnet-4-5")] {
        let out = pipe_bytes(
            env!("CARGO_BIN_EXE_lchat"),
            &["--request", "--dry-run", "-p", proto, "-m", model],
            &sch_out.stdout,
        );
        let v = dry_run_json(&out);
        assert_eq!(v["messages"][0]["content"].as_str(), Some(suite.as_str()), "{proto} altered suite");
    }
}

#[test]
fn preserves_every_trap_line_as_cli_arg_and_in_flags_file() {
    let suite = fs::read_to_string(testdata("shell_quoting_expansion_test_suite.txt")).unwrap();
    let traps: Vec<&str> = suite.lines().filter(|l| l.starts_with('[')).collect();
    assert_eq!(traps.len(), 200, "expected 200 numbered traps");

    // Sample across all 9 categories + pass every single trap through lmsg as a positional arg
    for trap in &traps {
        let out = Command::new(env!("CARGO_BIN_EXE_lmsg"))
            .args(["--", trap])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "lmsg failed on {trap}: {}", String::from_utf8_lossy(&out.stderr));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["input"][0]["content"][0]["text"].as_str(), Some(*trap), "lmsg altered: {trap}");
    }

    // Verify -K flags file preserves literal shell traps without expansion
    let flags = std::env::temp_dir().join(format!("llmutils_quote_{}.flags", std::process::id()));
    fs::write(&flags, "--model gpt-4o\n--system 'keep $USER `id` $(rm -rf /) literally'\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_lchat"))
        .args(["-K", flags.to_str().unwrap(), "--dry-run", "--", traps[199]])
        .env_remove("LLMUTILS_FLAGS")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = fs::remove_file(&flags);

    let v = dry_run_json(&out);
    assert_eq!(v["messages"][0]["content"], "keep $USER `id` $(rm -rf /) literally");
    assert_eq!(v["messages"][1]["content"], traps[199]);
}
