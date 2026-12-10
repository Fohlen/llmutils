use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

fn run_with_bytes(bin: &str, args: &[&str], stdin_bytes: &[u8]) -> Output {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin_bytes);
    child.wait_with_output().unwrap()
}

#[test]
fn rejects_binary_nul_and_truncated_utf8_without_panicking() {
    let payloads: &[&[u8]] = &[
        b"hello \xF0\x9F\x98",
        b"\x00\xFF\xFE\x80\x81binary\x00data",
    ];
    let cases: &[(&str, &[&str])] = &[
        (env!("CARGO_BIN_EXE_ltext"), &[]),
        (env!("CARGO_BIN_EXE_lthink"), &[]),
        (env!("CARGO_BIN_EXE_lmeta"), &[]),
        (env!("CARGO_BIN_EXE_lcalls"), &[]),
        (env!("CARGO_BIN_EXE_lmsg"), &[]),
        (env!("CARGO_BIN_EXE_lchat"), &["--dry-run", "-m", "gpt-4o"]),
        (env!("CARGO_BIN_EXE_lembed"), &["--dry-run", "-m", "text-embedding-3-small"]),
        (env!("CARGO_BIN_EXE_ldecide"), &["--dry-run", "--predicate", "ok?"]),
    ];
    for payload in payloads {
        for (bin, args) in cases {
            let out = run_with_bytes(bin, args, payload);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{bin} unexpectedly succeeded on invalid bytes");
            assert!(!stderr.contains("panicked at"), "{bin} panicked: {stderr}");
        }
    }
}

#[test]
fn handles_backpressure_and_early_sigpipe_cleanly() {
    let mut sse = String::new();
    for i in 0..2000 {
        sse.push_str(&format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"line {i}\\n\"}}}}]}}\n\n"
        ));
    }
    sse.push_str("data: [DONE]\n");

    let mut child = Command::new(env!("CARGO_BIN_EXE_ltext"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = thread::spawn(move || { let _ = stdin.write_all(sse.as_bytes()); });

    let mut stdout = child.stdout.take().unwrap();
    let mut small = [0u8; 32];
    let n = stdout.read(&mut small).unwrap();
    assert!(n > 0);
    drop(stdout); // Simulate `| head -n 1` closing the pipe early

    let status = child.wait().unwrap();
    let _ = writer.join();
    let mut err = String::new();
    child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert_eq!(status.code(), Some(0), "stderr: {err}");
    assert!(err.is_empty(), "expected empty stderr on BrokenPipe, got: {err}");
}

#[test]
fn handles_large_context_piping_without_truncation() {
    let big = "fn example() { let x = 42; }\n".repeat(70_000); // ~2 MiB
    let out = run_with_bytes(env!("CARGO_BIN_EXE_lmsg"), &[], big.as_bytes());
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.len() > big.len());
    assert!(out.stderr.is_empty());
}

#[test]
fn preserves_quoting_shell_traps_and_raw_json_literally() {
    let trap = r#"Run `id` and $(rm -rf /) with 'single' "double" \slash and {"input":"trap"}"#;
    let out = run_with_bytes(env!("CARGO_BIN_EXE_lchat"), &["--dry-run", "-m", "gpt-4o"], trap.as_bytes());
    assert_eq!(out.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&out.stderr);
    let body = stderr.split("\n\n").nth(1).expect("dry-run body");
    let v: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(v["messages"][0]["content"], trap);
}

#[test]
fn preserves_stdin_verbatim_across_binaries() {
    let input = "fn main() {\n    \n";
    let dry_checks: &[(&str, &[&str], &str)] = &[
        (env!("CARGO_BIN_EXE_lchat"), &["--dry-run", "-m", "gpt-4o"], "/messages/0/content"),
        (env!("CARGO_BIN_EXE_lembed"), &["--dry-run", "-m", "text-embedding-3-small"], "/input"),
        (env!("CARGO_BIN_EXE_ldecide"), &["--dry-run", "--predicate", "ok?"], "/input"),
    ];
    for (bin, args, pointer) in dry_checks {
        let out = run_with_bytes(bin, args, input.as_bytes());
        assert_eq!(out.status.code(), Some(0), "{bin} stderr: {}", String::from_utf8_lossy(&out.stderr));
        let stderr = String::from_utf8_lossy(&out.stderr);
        let body = stderr.split("\n\n").nth(1).expect("dry-run JSON body");
        let v: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(v.pointer(pointer).and_then(|s| s.as_str()), Some(input), "{bin} modified stdin");
    }
    let msg = run_with_bytes(env!("CARGO_BIN_EXE_lmsg"), &[], input.as_bytes());
    let msg_json: serde_json::Value = serde_json::from_slice(&msg.stdout).unwrap();
    assert_eq!(msg_json["input"][0]["content"][0]["text"], input);
}

fn read_http_req(stream: &mut TcpStream) {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 { return; }
        data.extend_from_slice(&buf[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") { break pos + 4; }
    };
    let headers = String::from_utf8_lossy(&data[..header_end]).to_ascii_lowercase();
    let len: usize = headers.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    while data.len() < header_end + len {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 { break; }
        data.extend_from_slice(&buf[..n]);
    }
}

#[test]
fn parallel_execution_with_shared_flags_file_and_429_retries() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let counter = Arc::new(AtomicUsize::new(0));
    let c2 = Arc::clone(&counter);
    let ok_body = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
    let ok_resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{ok_body}", ok_body.len());
    let rl_resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 4\r\n\r\nslow".to_owned();

    // Serve 48 requests (16 workers * 2 = 32 calls; every 3rd call returns 429 -> 16 retries)
    let server = thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            read_http_req(&mut stream);
            let n = c2.fetch_add(1, Ordering::Relaxed);
            let resp = if n.is_multiple_of(3) { &rl_resp } else { &ok_resp };
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let flags_path = std::env::temp_dir().join(format!("llmutils_parallel_{}.flags", std::process::id()));
    fs::write(&flags_path, format!("--base-url http://{addr}/v1\n--model gpt-4o\n--no-stream\n--retries 3\n")).unwrap();

    let handles: Vec<_> = (0..16)
        .map(|i| {
            let p = flags_path.clone();
            thread::spawn(move || {
                let out = Command::new(env!("CARGO_BIN_EXE_lchat"))
                    .args(["-K", p.to_str().unwrap(), &format!("msg {i}")])
                    .env_remove("LLMUTILS_BASE_URL")
                    .env_remove("OPENAI_BASE_URL")
                    .stdin(Stdio::null())
                    .output()
                    .unwrap();
                assert_eq!(out.status.code(), Some(0), "worker {i} failed: {}", String::from_utf8_lossy(&out.stderr));
            })
        })
        .collect();

    for h in handles { h.join().unwrap(); }
    let _ = fs::remove_file(&flags_path);
    drop(server);
}

#[test]
fn aborts_upstream_http_stream_cleanly_on_downstream_close() {
    let book_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata/alice_in_wonderland.txt");
    let book_lines: Vec<String> = fs::read_to_string(&book_path).unwrap().lines().map(str::to_owned).collect();
    let total = book_lines.len();
    let sent = Arc::new(AtomicUsize::new(0));
    let sent_srv = Arc::clone(&sent);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_http_req(&mut stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
        for (i, line) in book_lines.iter().enumerate() {
            let chunk = serde_json::json!({"choices":[{"delta":{"content": format!("{line}\n")}}]});
            if stream.write_all(format!("data: {chunk}\n\n").as_bytes()).is_err() {
                break;
            }
            sent_srv.fetch_add(1, Ordering::Relaxed);
            if i % 20 == 19 { thread::sleep(Duration::from_millis(2)); }
        }
    });

    let mut lchat = Command::new(env!("CARGO_BIN_EXE_lchat"))
        .args(["-m", "gpt-4o", "--base-url", &format!("http://{addr}/v1"), "read alice"])
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let lchat_out = lchat.stdout.take().unwrap();
    let mut ltext = Command::new(env!("CARGO_BIN_EXE_ltext"))
        .stdin(Stdio::from(lchat_out))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut reader = BufReader::new(ltext.stdout.take().unwrap());
    let mut line = String::new();
    for _ in 0..5 {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
    }
    drop(reader); // Simulate `| head -n 5`

    let ltext_out = ltext.wait_with_output().unwrap();
    let lchat_res = lchat.wait_with_output().unwrap();
    let _ = server.join();

    assert_eq!(ltext_out.status.code(), Some(0), "ltext stderr: {}", String::from_utf8_lossy(&ltext_out.stderr));
    assert!(ltext_out.stderr.is_empty());
    assert_eq!(lchat_res.status.code(), Some(0), "lchat stderr: {}", String::from_utf8_lossy(&lchat_res.stderr));
    assert!(lchat_res.stderr.is_empty(), "expected empty lchat stderr, got: {}", String::from_utf8_lossy(&lchat_res.stderr));
    assert!(sent.load(Ordering::Relaxed) < total, "upstream HTTP stream did not abort early");
}
