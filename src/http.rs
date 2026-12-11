//! Resilient HTTP/TLS transport with retries, streaming passthrough, and header redaction.
//!
//! Retries are strictly limited to the **pre-first-byte** boundary: once any
//! response byte has been written to `stdout`, a mid-stream disconnect fails
//! immediately without retrying to avoid corrupting downstream pipes.

use std::io::{self, Read, Write};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::config::{
    EXIT_AUTH, EXIT_RUNTIME, EXIT_TIMEOUT, EXIT_TRANSIENT, ExitError, Provider, env_non_empty,
    resolve_anthropic_version,
};

const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RETRY_AFTER_SECS: u64 = 60;

/// HTTP transport or status error (alias for [`ExitError`]).
pub type HttpError = ExitError;

/// Synchronous HTTP client backed by `ureq` + `rustls` with `Retry-After` and jittered backoff.
pub struct HttpClient {
    agent: ureq::Agent,
    retries: u32,
    verbose: bool,
}

impl HttpClient {
    /// Create a new client with total timeout `timeout_secs` and up to `retries` attempts on transient errors.
    pub fn new(timeout_secs: u64, retries: u32, verbose: bool) -> Self {
        let total = Duration::from_secs(timeout_secs.max(1));
        let connect = Duration::from_secs(timeout_secs.clamp(1, 15));
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(connect))
            .timeout_global(Some(total))
            .http_status_as_error(false)
            .build();
        Self { agent: config.into(), retries, verbose }
    }

    /// Send a `GET` request and return the UTF-8 response body (capped at 16 MiB).
    pub fn get_text(&self, url: &str, headers: &[(&str, String)]) -> Result<String, HttpError> {
        self.with_retries(|| self.send_get(url, headers))
    }

    /// `POST` a JSON body and stream the raw response bytes into `out` in 4 KiB chunks.
    pub fn post_json_stream(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: &str,
        out: &mut dyn Write,
    ) -> Result<(), HttpError> {
        self.with_retries(|| self.send_post_stream(url, headers, body, out))
    }

    fn with_retries<T, F>(&self, mut op: F) -> Result<T, HttpError>
    where
        F: FnMut() -> Result<T, AttemptErr>,
    {
        let mut attempt = 0;
        loop {
            match op() {
                Ok(value) => return Ok(value),
                Err(AttemptErr::Retryable { err, retry_after }) if attempt < self.retries => {
                    self.sleep_before_retry(attempt, retry_after, &err);
                    attempt += 1;
                }
                Err(AttemptErr::Retryable { err, .. } | AttemptErr::Fatal(err)) => return Err(err),
            }
        }
    }

    fn send_post_stream(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: &str,
        out: &mut dyn Write,
    ) -> Result<(), AttemptErr> {
        let mut req = self.agent.post(url).header("Content-Type", "application/json");
        for (name, value) in headers {
            req = req.header(*name, value.as_str());
        }
        let mut resp = req.send(body).map_err(classify_transport_error)?;
        let status = resp.status().as_u16();
        let retry_after = parse_retry_after(resp.headers().get("retry-after"));
        if (200..300).contains(&status) {
            return stream_to_writer(resp.body_mut().as_reader(), out);
        }
        let err_body = read_capped_body(resp.body_mut().as_reader())?;
        Err(classify_http_status(status, &err_body, retry_after))
    }

    fn sleep_before_retry(&self, attempt: u32, retry_after: Option<Duration>, err: &HttpError) {
        let delay = retry_after.unwrap_or_else(|| backoff_delay(attempt));
        if self.verbose {
            eprintln!("retrying ({}/{}) in {}ms: {err}", attempt + 1, self.retries, delay.as_millis());
        }
        thread::sleep(delay);
    }

    fn send_get(&self, url: &str, headers: &[(&str, String)]) -> Result<String, AttemptErr> {
        let mut req = self.agent.get(url);
        for (name, value) in headers {
            req = req.header(*name, value.as_str());
        }
        let mut resp = req.call().map_err(classify_transport_error)?;
        let status = resp.status().as_u16();
        let retry_after = parse_retry_after(resp.headers().get("retry-after"));
        let body = read_capped_body(resp.body_mut().as_reader())?;
        if (200..300).contains(&status) {
            return Ok(body);
        }
        Err(classify_http_status(status, &body, retry_after))
    }
}

enum AttemptErr {
    Retryable { err: HttpError, retry_after: Option<Duration> },
    Fatal(HttpError),
}

/// Build authentication and version headers for `provider`, honoring `ANTHROPIC_VERSION`.
pub fn provider_headers(provider: Provider, api_key: Option<&str>) -> Vec<(&'static str, String)> {
    provider_headers_with_version(provider, api_key, None)
}

/// Build authentication and version headers for `provider` with an optional explicit `anthropic-version` override.
pub fn provider_headers_with_version(
    provider: Provider,
    api_key: Option<&str>,
    anthropic_version: Option<&str>,
) -> Vec<(&'static str, String)> {
    match provider {
        Provider::OpenAi => api_key
            .map(|k| vec![("Authorization", format!("Bearer {k}"))])
            .unwrap_or_default(),
        Provider::Anthropic => {
            let mut headers = Vec::with_capacity(2);
            if let Some(k) = api_key {
                headers.push(("x-api-key", k.to_owned()));
            }
            let version = resolve_anthropic_version(anthropic_version, env_non_empty);
            headers.push(("anthropic-version", version));
            headers
        }
        Provider::Gemini => api_key
            .map(|k| vec![("x-goog-api-key", k.to_owned())])
            .unwrap_or_default(),
    }
}

/// Format a sanitized `--dry-run` HTTP request preview with secret headers redacted.
pub fn format_dry_run(method: &str, url: &str, headers: &[(&str, String)], body: Option<&str>) -> String {
    let mut out = format!("{method} {url}\n");
    for (name, value) in headers {
        let display = if is_secret_header(name) { "[REDACTED]" } else { value.as_str() };
        out.push_str(&format!("{name}: {display}\n"));
    }
    if let Some(payload) = body {
        out.push_str(&format!("\n{payload}\n"));
    }
    out
}

fn is_secret_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("x-api-key")
        || name.eq_ignore_ascii_case("x-goog-api-key")
}

fn stream_to_writer(mut reader: impl Read, out: &mut dyn Write) -> Result<(), AttemptErr> {
    let mut buf = [0u8; 4096];
    let mut wrote_any = false;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(err) => return Err(stream_read_error(err, wrote_any)),
        };
        if !write_chunk(out, &buf[..n])? {
            return Ok(());
        }
        wrote_any = true;
    }
}

fn write_chunk(out: &mut dyn Write, chunk: &[u8]) -> Result<bool, AttemptErr> {
    match out.write_all(chunk).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(err) => Err(AttemptErr::Fatal(HttpError::new(EXIT_RUNTIME, format!("write failed: {err}")))),
    }
}

fn stream_read_error(err: io::Error, wrote_any: bool) -> AttemptErr {
    let http_err = HttpError::new(EXIT_TRANSIENT, format!("stream interrupted: {err}"));
    if wrote_any {
        AttemptErr::Fatal(http_err)
    } else {
        AttemptErr::Retryable { err: http_err, retry_after: None }
    }
}

fn read_capped_body(reader: impl Read) -> Result<String, AttemptErr> {
    let mut buf = Vec::new();
    reader.take(MAX_BODY_BYTES + 1).read_to_end(&mut buf).map_err(|err| AttemptErr::Retryable {
        err: HttpError::new(EXIT_TRANSIENT, format!("failed reading response: {err}")),
        retry_after: None,
    })?;
    if buf.len() as u64 > MAX_BODY_BYTES {
        return Err(AttemptErr::Fatal(HttpError::new(EXIT_RUNTIME, format!("response exceeded {MAX_BODY_BYTES} byte limit"))));
    }
    String::from_utf8(buf).map_err(|err| AttemptErr::Fatal(HttpError::new(EXIT_RUNTIME, format!("invalid UTF-8: {err}"))))
}

fn classify_transport_error(err: ureq::Error) -> AttemptErr {
    match err {
        ureq::Error::Timeout(_) => AttemptErr::Retryable { err: HttpError::new(EXIT_TIMEOUT, format!("request timed out: {err}")), retry_after: None },
        ureq::Error::Tls(_) => AttemptErr::Fatal(HttpError::new(EXIT_RUNTIME, format!("TLS error: {err}"))),
        other => AttemptErr::Retryable { err: HttpError::new(EXIT_TRANSIENT, format!("network error: {other}")), retry_after: None },
    }
}

fn classify_http_status(status: u16, body: &str, retry_after: Option<Duration>) -> AttemptErr {
    let snippet: String = body.trim().chars().take(1024).collect();
    let msg = format!("HTTP {status}: {snippet}");
    match status {
        401 | 403 => AttemptErr::Fatal(HttpError::new(EXIT_AUTH, msg)),
        408 | 429 | 500 | 502 | 503 | 504 | 529 => AttemptErr::Retryable { err: HttpError::new(EXIT_TRANSIENT, msg), retry_after },
        _ => AttemptErr::Fatal(HttpError::new(EXIT_RUNTIME, msg)),
    }
}

fn parse_retry_after(val: Option<&ureq::http::HeaderValue>) -> Option<Duration> {
    let secs = val?.to_str().ok()?.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS)))
}

fn backoff_delay(attempt: u32) -> Duration {
    let base_ms = 1_000u64.saturating_mul(1u64 << attempt.min(5));
    let jitter_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos() % 250));
    Duration::from_millis(base_ms + jitter_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secret_headers_in_dry_run() {
        let headers = provider_headers(Provider::Anthropic, Some("sk-ant-secret"));
        let out = format_dry_run("GET", "https://api.anthropic.com/v1/models", &headers, None);
        assert!(out.contains("x-api-key: [REDACTED]"));
        assert!(!out.contains("sk-ant-secret"));
        assert!(out.contains("anthropic-version: 2023-06-01"));

        let g_headers = provider_headers(Provider::Gemini, Some("AIza-secret"));
        let g_out = format_dry_run("GET", "https://generativelanguage.googleapis.com/v1beta/models", &g_headers, None);
        assert!(g_out.contains("x-goog-api-key: [REDACTED]"));
        assert!(!g_out.contains("AIza-secret"));

        let custom = provider_headers_with_version(Provider::Anthropic, Some("k"), Some("2025-01-01"));
        let custom_out = format_dry_run("GET", "https://api.anthropic.com/v1/models", &custom, None);
        assert!(custom_out.contains("anthropic-version: 2025-01-01"));
    }

    #[test]
    fn classifies_retryable_and_fatal_statuses() {
        assert!(matches!(classify_http_status(429, "rate limit", None), AttemptErr::Retryable { .. }));
        assert!(matches!(classify_http_status(529, "overloaded", None), AttemptErr::Retryable { .. }));
        assert!(matches!(classify_http_status(401, "bad key", None), AttemptErr::Fatal(e) if e.code == EXIT_AUTH));
        assert!(matches!(classify_http_status(400, "bad req", None), AttemptErr::Fatal(e) if e.code == EXIT_RUNTIME));
    }
}
