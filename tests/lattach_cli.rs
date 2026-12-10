use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata/attach")
        .join(name)
        .display()
        .to_string()
}

fn pipe_cmd(bin: &str, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn attaches_text_png_and_pdf_into_openresponses() {
    let out = Command::new(env!("CARGO_BIN_EXE_lattach"))
        .args([fixture("note.md"), fixture("pixel.png"), fixture("sample.pdf")])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));

    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let parts = v["input"][0]["content"].as_array().unwrap();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0]["type"], "input_text");
    assert!(parts[0]["text"].as_str().unwrap().contains("<document name="));
    assert_eq!(parts[1]["type"], "input_image");
    assert!(parts[1]["image_url"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert_eq!(parts[2]["type"], "input_file");
    assert_eq!(parts[2]["filename"], "sample.pdf");
    assert!(parts[2]["file_data"].as_str().unwrap().starts_with("data:application/pdf;base64,"));
}

#[test]
fn compiles_multimodal_pipeline_across_all_protocols() {
    let attached = Command::new(env!("CARGO_BIN_EXE_lattach"))
        .args([fixture("note.md"), fixture("pixel.png"), fixture("sample.pdf")])
        .stdin(Stdio::null())
        .output()
        .unwrap()
        .stdout;
    let with_msg = pipe_cmd(env!("CARGO_BIN_EXE_lmsg"), &["Summarize all files"], &attached).stdout;

    let chat = pipe_cmd(env!("CARGO_BIN_EXE_lchat"), &["--request", "--dry-run", "-m", "gpt-4o"], &with_msg);
    assert_eq!(chat.status.code(), Some(0));
    let chat_err = String::from_utf8_lossy(&chat.stderr);
    assert!(chat_err.contains("\"type\":\"image_url\"") && chat_err.contains("\"type\":\"file\""));

    let resp = pipe_cmd(env!("CARGO_BIN_EXE_lchat"), &["--request", "--dry-run", "-p", "openai-responses", "-m", "gpt-4o"], &with_msg);
    assert_eq!(resp.status.code(), Some(0));
    let resp_err = String::from_utf8_lossy(&resp.stderr);
    assert!(resp_err.contains("\"type\":\"input_image\"") && resp_err.contains("\"type\":\"input_file\""));

    let ant = pipe_cmd(env!("CARGO_BIN_EXE_lchat"), &["--request", "--dry-run", "-p", "anthropic", "-m", "claude-sonnet-4-5"], &with_msg);
    assert_eq!(ant.status.code(), Some(0));
    let ant_err = String::from_utf8_lossy(&ant.stderr);
    assert!(ant_err.contains("\"type\":\"image\"") && ant_err.contains("\"type\":\"document\""));
    assert!(ant_err.contains("\"media_type\":\"image/png\"") && ant_err.contains("\"media_type\":\"application/pdf\""));
}

#[test]
fn enforces_max_bytes_and_usage_errors() {
    let too_big = Command::new(env!("CARGO_BIN_EXE_lattach"))
        .args(["--max-bytes", "10", &fixture("pixel.png")])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(too_big.status.code(), Some(1));

    let no_args = Command::new(env!("CARGO_BIN_EXE_lattach")).stdin(Stdio::null()).output().unwrap();
    assert_eq!(no_args.status.code(), Some(2));
}
