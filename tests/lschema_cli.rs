use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn schema_path(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata/schemas")
        .join(name)
        .display()
        .to_string()
}

fn run_lschema(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lschema"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn wraps_plain_text_with_openresponses_json_schema() {
    let path = schema_path("person.schema.json");
    let out = run_lschema(&[&path], "Alice is 30\n");
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["input"], "Alice is 30\n");
    assert_eq!(v["text"]["format"]["type"], "json_schema");
    assert_eq!(v["text"]["format"]["name"], "person");
    assert_eq!(v["text"]["format"]["strict"], true);
    assert_eq!(v["text"]["format"]["schema"]["required"][0], "name");
}

#[test]
fn preserves_existing_openresponses_fields_and_flags() {
    let path = schema_path("person.schema.json");
    let existing = r#"{"instructions":"be brief","input":"Bob is 40","store":false}"#;
    let out = run_lschema(&["--name", "custom_person", "--no-strict", "--pretty-print", &path], existing);
    assert_eq!(out.status.code(), Some(0));
    let raw = String::from_utf8_lossy(&out.stdout);
    assert!(raw.contains("  \"instructions\""));
    let v: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["instructions"], "be brief");
    assert_eq!(v["store"], false);
    assert_eq!(v["text"]["format"]["name"], "custom_person");
    assert_eq!(v["text"]["format"]["strict"], false);
}

#[test]
fn errors_on_missing_file_or_bad_flag() {
    assert_eq!(run_lschema(&[], "").status.code(), Some(2));
    assert_eq!(run_lschema(&["--nope"], "").status.code(), Some(2));
    assert_eq!(run_lschema(&["/nonexistent/schema.json"], "").status.code(), Some(1));
}
