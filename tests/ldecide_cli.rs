use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use httpmock::prelude::*;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel).display().to_string()
}

fn ldecide_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ldecide"));
    for var in ["LLMUTILS_API_KEY", "OPENAI_API_KEY", "LLMUTILS_BASE_URL", "OPENAI_BASE_URL", "LDECIDE_MODEL", "LDECIDE_PROVIDER", "LLMUTILS_FLAGS"] {
        cmd.env_remove(var);
    }
    cmd
}

#[test]
fn sends_predicate_choice_score_and_questions_file() {
    let server = MockServer::start();
    let m_cli = server.mock(|when, then| {
        when.method(POST)
            .path("/v1/decisions")
            .header("authorization", "Bearer sk-dec")
            .body_includes("\"model\":\"gpt-6-luna\"")
            .body_includes("\"type\":\"predicate\"")
            .body_includes("\"choices\":[\"billing\",\"tech\",\"returns\"]")
            .body_includes("\"levels\":[\"low\",\"medium\",\"high\"]");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("decide/decision_response.json"));
    });
    let m_file = server.mock(|when, then| {
        when.method(POST).path("/file/decisions").body_includes("\"name\":\"damaged\"");
        then.status(200).header("content-type", "application/json").body_from_file(testdata("decide/decision_response.json"));
    });

    let expected = fs::read_to_string(testdata("decide/decision_response.json")).unwrap();
    let out = ldecide_cmd()
        .args([
            "--base-url", &server.url("/v1"),
            "--predicate", "Is the item damaged?",
            "--choice", "billing,tech,returns", "Which queue?",
            "--score", "low,medium,high", "Urgency level",
            "The package arrived with a broken screen.",
        ])
        .env("OPENAI_API_KEY", "sk-dec")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);

    let qfile = testdata("decide/questions.json");
    let from_file = ldecide_cmd()
        .args(["--base-url", &server.url("/file"), "--questions", &qfile, "Broken screen"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(from_file.status.code(), Some(0));

    m_cli.assert_calls(1);
    m_file.assert_calls(1);
}

#[test]
fn supports_dry_run_redaction_jev_and_usage_errors() {
    let dry = ldecide_cmd()
        .args(["--dry-run", "--predicate", "Damaged?", "Broken"])
        .env("OPENAI_API_KEY", "sk-secret-dec")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(dry.status.code(), Some(0));
    assert!(dry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&dry.stderr);
    assert!(stderr.contains("Authorization: [REDACTED]") && !stderr.contains("sk-secret-dec"));

    assert_eq!(ldecide_cmd().args(["hello"]).stdin(Stdio::null()).output().unwrap().status.code(), Some(2));
    assert_eq!(ldecide_cmd().args(["--choice", "onlyone", "Pick?", "hi"]).stdin(Stdio::null()).output().unwrap().status.code(), Some(2));

    let jev = ldecide_cmd()
        .args(["-p", "jev", "--base-url", "https://api.edenai.run/v3/alpha", "--dry-run", "--predicate", "Damaged?", "--choice", "billing,tech", "Queue?", "--score", "low,high", "Urgency?", "Broken screen"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(jev.status.code(), Some(0));
    let jev_err = String::from_utf8_lossy(&jev.stderr);
    assert!(jev_err.contains("POST https://api.edenai.run/v3/alpha/decisions"));
    assert!(jev_err.contains("\"model\":\"typesafe/jev-latest\"") && jev_err.contains("\"state\":\"Broken screen\""));
    assert!(jev_err.contains("\"type\":\"noul\"") && jev_err.contains("\"criteria\":{\"billing\":\"billing\",\"tech\":\"tech\"}"));
    assert!(jev_err.contains("\"criteria\":[\"low\",\"high\"]"));
}
