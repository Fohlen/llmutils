use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use httpmock::prelude::*;

fn testdata(rel: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata")
        .join(rel)
        .to_string_lossy()
        .into_owned()
}

fn spawn_lchat(base_url: &str, retries: &str, prompt: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_lchat"))
        .args(["-m", "gpt-4o", "--no-stream", "--base-url", base_url, "--retries", retries, "--timeout", "15", prompt])
        .env_remove("LLMUTILS_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("LLMUTILS_FLAGS")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn run_wave(base_url: &str, count: usize, wave: usize) {
    let handles: Vec<_> = (0..count)
        .map(|i| {
            let url = base_url.to_owned();
            thread::spawn(move || {
                let out = spawn_lchat(&url, "4", &format!("wave {wave} req {i}"));
                assert_eq!(out.status.code(), Some(0), "w{wave}/r{i} failed: {}", String::from_utf8_lossy(&out.stderr));
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn on_ramp_concurrency_throttling_with_httpmock() {
    static WINDOW: OnceLock<Mutex<VecDeque<Instant>>> = OnceLock::new();
    let window = WINDOW.get_or_init(|| Mutex::new(VecDeque::new()));
    window.lock().unwrap().clear();

    let server = MockServer::start();
    let throttle_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/chat/completions").is_true(|_| {
            let mut q = WINDOW.get().unwrap().lock().unwrap();
            let now = Instant::now();
            while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_millis(120)) {
                q.pop_front();
            }
            if q.len() >= 10 {
                true
            } else {
                q.push_back(now);
                false
            }
        });
        then.status(429).header("retry-after", "1").body("concurrency limit exceeded");
    });
    let ok_mock = server.mock(|when, then| {
        when.method(POST).path("/v1/chat/completions");
        then.status(200)
            .delay(Duration::from_millis(30))
            .header("content-type", "application/json")
            .body_from_file(testdata("chat/openai_chat.json"));
    });

    let base_url = server.url("/v1");
    run_wave(&base_url, 4, 1);
    thread::sleep(Duration::from_millis(140));
    run_wave(&base_url, 8, 2);
    thread::sleep(Duration::from_millis(140));
    run_wave(&base_url, 16, 3); // Exceeds 10-req/120ms cap -> triggers 429s + recovery

    assert!(throttle_mock.calls() >= 6, "expected >= 6 throttled 429s on ramp peak, got {}", throttle_mock.calls());
    ok_mock.assert_calls(28);
}

fn drain_request(stream: &mut TcpStream) {
    let mut buf = [0u8; 4096];
    let mut data = Vec::new();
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

fn handle_weak_conn(
    mut stream: TcpStream,
    seen: &AtomicUsize,
    in_flight: &AtomicUsize,
    dropped: &AtomicUsize,
    limited: &AtomicUsize,
    body: &str,
) {
    let req_num = seen.fetch_add(1, Ordering::SeqCst) + 1;
    let current = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
    let overloaded = req_num <= 6 || current > 10;
    if overloaded && req_num.is_multiple_of(2) {
        dropped.fetch_add(1, Ordering::Relaxed);
        drop(stream);
    } else if overloaded {
        limited.fetch_add(1, Ordering::Relaxed);
        drain_request(&mut stream);
        let _ = stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 4\r\n\r\nbusy");
    } else {
        drain_request(&mut stream);
        thread::sleep(Duration::from_millis(40));
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        let _ = stream.write_all(resp.as_bytes());
    }
    in_flight.fetch_sub(1, Ordering::SeqCst);
}

#[test]
fn burst_overload_drops_connections_and_returns_429_until_recovered() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let ok_body = Arc::new(fs::read_to_string(testdata("chat/openai_chat.json")).unwrap());
    let seen = Arc::new(AtomicUsize::new(0));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::new(AtomicUsize::new(0));
    let limited = Arc::new(AtomicUsize::new(0));

    let (sn, inf, drp, lim, body) = (Arc::clone(&seen), Arc::clone(&in_flight), Arc::clone(&dropped), Arc::clone(&limited), Arc::clone(&ok_body));
    let _server = thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let (sn, inf, drp, lim, body) = (Arc::clone(&sn), Arc::clone(&inf), Arc::clone(&drp), Arc::clone(&lim), Arc::clone(&body));
            thread::spawn(move || handle_weak_conn(stream, &sn, &inf, &drp, &lim, &body));
        }
    });

    let base_url = format!("http://{addr}/v1");
    let handles: Vec<_> = (0..24)
        .map(|i| {
            let url = base_url.clone();
            let expected = Arc::clone(&ok_body);
            thread::spawn(move || {
                let out = spawn_lchat(&url, "4", &format!("burst {i}"));
                assert_eq!(out.status.code(), Some(0), "burst {i} failed: {}", String::from_utf8_lossy(&out.stderr));
                assert_eq!(String::from_utf8_lossy(&out.stdout), *expected);
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert!(dropped.load(Ordering::Relaxed) > 0, "expected >= 1 dropped TCP connection");
    assert!(limited.load(Ordering::Relaxed) > 0, "expected >= 1 429 response");
}
