use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

fn read_fixture(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel);
    fs::read_to_string(&path).unwrap()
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

fn lembed_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lembed"));
    for var in ["LLMUTILS_API_KEY", "OPENAI_API_KEY", "LLMUTILS_BASE_URL", "OPENAI_BASE_URL", "LLMUTILS_MODEL", "LEMBED_MODEL", "LLMUTILS_FLAGS"] {
        cmd.env_remove(var);
    }
    cmd
}

#[test]
fn embeds_single_and_batch_lines_with_raw_passthrough() {
    let body = read_fixture("embed/openai_embed.json");
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let (base_url, handle) = spawn_mock_server(vec![resp.clone(), resp]);

    let single = lembed_cmd()
        .args(["-m", "text-embedding-3-small", "--base-url", &base_url, "--dimensions", "256", "hello world"])
        .env("OPENAI_API_KEY", "sk-emb")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(single.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&single.stdout), body);

    let mut batch_child = lembed_cmd()
        .args(["-m", "text-embedding-3-small", "--base-url", &base_url, "--lines", "--encoding-format", "float"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    batch_child.stdin.take().unwrap().write_all(b"first line\n\nsecond line\n").unwrap();
    let batch = batch_child.wait_with_output().unwrap();
    assert_eq!(batch.status.code(), Some(0));

    let reqs = handle.join().unwrap();
    assert!(reqs[0].contains("POST /v1/embeddings HTTP/1.1"));
    assert!(reqs[0].contains("\"dimensions\":256") && reqs[0].contains("\"input\":\"hello world\""));
    assert!(reqs[1].contains("\"input\":[\"first line\",\"second line\"]") && reqs[1].contains("\"encoding_format\":\"float\""));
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
