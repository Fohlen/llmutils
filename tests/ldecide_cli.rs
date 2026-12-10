use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

fn fixture_path(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel).display().to_string()
}

fn read_http_request(stream: &mut TcpStream) -> String {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut buf).unwrap();
        if n == 0 { return String::from_utf8_lossy(&data).into_owned(); }
        data.extend_from_slice(&buf[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") { break pos + 4; }
    };
    let headers = String::from_utf8_lossy(&data[..header_end]).to_ascii_lowercase();
    let len: usize = headers.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    while data.len() < header_end + len {
        let n = stream.read(&mut buf).unwrap();
        if n == 0 { break; }
        data.extend_from_slice(&buf[..n]);
    }
    String::from_utf8_lossy(&data).into_owned()
}

fn spawn_mock_server(responses: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut seen = Vec::new();
        for resp in responses {
            let (mut stream, _) = listener.accept().unwrap();
            seen.push(read_http_request(&mut stream));
            stream.write_all(resp.as_bytes()).unwrap();
        }
        seen
    });
    (format!("http://{addr}/v1"), handle)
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
    let body = fs::read_to_string(fixture_path("decide/decision_response.json")).unwrap();
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let (base_url, handle) = spawn_mock_server(vec![resp.clone(), resp]);

    let out = ldecide_cmd()
        .args([
            "--base-url", &base_url,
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
    assert_eq!(String::from_utf8_lossy(&out.stdout), body);

    let qfile = fixture_path("decide/questions.json");
    let from_file = ldecide_cmd()
        .args(["--base-url", &base_url, "--questions", &qfile, "Broken screen"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(from_file.status.code(), Some(0));

    let reqs = handle.join().unwrap();
    assert!(reqs[0].contains("POST /v1/decisions HTTP/1.1"));
    assert!(reqs[0].contains("\"model\":\"gpt-6-luna\""));
    assert!(reqs[0].contains("\"type\":\"predicate\"") && reqs[0].contains("\"choices\":[\"billing\",\"tech\",\"returns\"]") && reqs[0].contains("\"levels\":[\"low\",\"medium\",\"high\"]"));
    assert!(reqs[1].contains("\"name\":\"damaged\""));
}

#[test]
fn supports_dry_run_redaction_and_usage_errors() {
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
        .args(["-p", "jev", "--base-url", "https://api.edenai.run/v3/alpha", "--dry-run", "--predicate", "Damaged?", "--choice", "billing,tech", "Queue?", "Broken screen"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(jev.status.code(), Some(0));
    let jev_err = String::from_utf8_lossy(&jev.stderr);
    assert!(jev_err.contains("POST https://api.edenai.run/v3/alpha/decisions"));
    assert!(jev_err.contains("\"model\":\"typesafe/jev-latest\"") && jev_err.contains("\"state\":\"Broken screen\""));
    assert!(jev_err.contains("\"type\":\"noul\"") && jev_err.contains("\"criteria\":{\"billing\":\"billing\",\"tech\":\"tech\"}"));
}
