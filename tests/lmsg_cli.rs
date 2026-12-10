use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn run_lmsg(args: &[&str], stdin: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lmsg"));
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().unwrap();
    if let Some(data) = stdin {
        child.stdin.take().unwrap().write_all(data.as_bytes()).unwrap();
    }
    child.wait_with_output().unwrap()
}

#[test]
fn composes_system_user_and_assistant_messages() {
    let s1 = run_lmsg(&["-r", "system", "Be concise."], None);
    assert_eq!(s1.status.code(), Some(0));

    let s2 = run_lmsg(&["Hello"], Some(&String::from_utf8_lossy(&s1.stdout)));
    assert_eq!(s2.status.code(), Some(0));

    let s3 = run_lmsg(&["-r", "assistant", "Hi there!"], Some(&String::from_utf8_lossy(&s2.stdout)));
    assert_eq!(s3.status.code(), Some(0));

    let s4 = run_lmsg(&["Follow up"], Some(&String::from_utf8_lossy(&s3.stdout)));
    assert_eq!(s4.status.code(), Some(0));

    let v: Value = serde_json::from_slice(&s4.stdout).unwrap();
    assert_eq!(v["instructions"], "Be concise.");
    assert_eq!(v["input"].as_array().unwrap().len(), 3);
    assert_eq!(v["input"][0]["role"], "user");
    assert_eq!(v["input"][0]["content"][0]["type"], "input_text");
    assert_eq!(v["input"][1]["role"], "assistant");
    assert_eq!(v["input"][1]["content"][0]["type"], "output_text");
    assert_eq!(v["input"][2]["content"][0]["text"], "Follow up");
}

#[test]
fn reads_from_file_and_upgrades_string_input() {
    let riddle = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/prompts/riddle.txt");
    let out = run_lmsg(&["-f", riddle.to_str().unwrap()], Some(r#"{"input":"Context"}"#));
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["input"][0]["content"][0]["text"], "Context");
    assert!(v["input"][1]["content"][0]["text"].as_str().unwrap().contains("three light switches"));
}

#[test]
fn accepts_plain_stdin_and_rejects_bad_role_or_empty() {
    let from_stdin = run_lmsg(&["-r", "system"], Some("Act as a reviewer.\n"));
    assert_eq!(from_stdin.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&from_stdin.stdout).unwrap();
    assert_eq!(v["instructions"], "Act as a reviewer.\n");

    assert_eq!(run_lmsg(&["-r", "wizard", "hi"], None).status.code(), Some(2));
    assert_eq!(run_lmsg(&[], None).status.code(), Some(2));
}
