//! Shared exit codes, provider auth/URL resolution, and stdin reading.

use std::fmt;
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::Path;

/// Exit code `0`: command succeeded.
pub const EXIT_OK: u8 = 0;
/// Exit code `1`: runtime, I/O, or non-retryable HTTP error.
pub const EXIT_RUNTIME: u8 = 1;
/// Exit code `2`: invalid CLI flags or malformed input.
pub const EXIT_USAGE: u8 = 2;
/// Exit code `3`: missing or rejected API credentials (`401`/`403`).
pub const EXIT_AUTH: u8 = 3;
/// Exit code `4`: transient error after retry exhaustion (`429`/`5xx`).
pub const EXIT_TRANSIENT: u8 = 4;
/// Exit code `5`: request timed out.
pub const EXIT_TIMEOUT: u8 = 5;

/// Default `anthropic-version` HTTP header sent to Anthropic endpoints.
pub const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Authentication and default-endpoint provider family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// OpenAI and OpenAI-compatible APIs (`Authorization: Bearer ...`).
    OpenAi,
    /// Anthropic Messages API (`x-api-key` + `anthropic-version`).
    Anthropic,
    /// Google Gemini API (`x-goog-api-key`).
    Gemini,
}

impl Provider {
    /// Parse `"openai"`, `"anthropic"`, or `"gemini"` (case-insensitive).
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "openai" => Ok(Self::OpenAi),
            "anthropic" => Ok(Self::Anthropic),
            "gemini" => Ok(Self::Gemini),
            other => Err(ConfigError::usage(format!(
                "unsupported provider '{other}' (expected 'openai', 'anthropic', or 'gemini')"
            ))),
        }
    }

    /// Default base URL for this provider when no override is configured.
    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
        }
    }

    /// Default environment variable name holding the provider's API key.
    pub fn default_api_key_env(self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_API_KEY",
            Self::Anthropic => "ANTHROPIC_API_KEY",
            Self::Gemini => "GEMINI_API_KEY",
        }
    }

    /// Provider-specific base URL environment variable (`OPENAI_BASE_URL` / `ANTHROPIC_BASE_URL` / `GEMINI_BASE_URL`).
    pub fn default_base_url_env(self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_BASE_URL",
            Self::Anthropic => "ANTHROPIC_BASE_URL",
            Self::Gemini => "GEMINI_BASE_URL",
        }
    }
}

/// Crate-wide error carrying a standardized Unix process exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitError {
    /// Process exit code (`EXIT_RUNTIME`, `EXIT_USAGE`, `EXIT_AUTH`, `EXIT_TRANSIENT`, or `EXIT_TIMEOUT`).
    pub code: u8,
    /// Human-readable error message for `stderr`.
    pub message: String,
}

impl ExitError {
    /// Construct an [`ExitError`] with an explicit exit code.
    pub fn new(code: u8, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    /// Construct an [`EXIT_RUNTIME`] error.
    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new(EXIT_RUNTIME, message)
    }

    /// Construct an [`EXIT_USAGE`] error.
    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(EXIT_USAGE, message)
    }

    /// Construct an [`EXIT_AUTH`] error.
    pub fn auth(message: impl Into<String>) -> Self {
        Self::new(EXIT_AUTH, message)
    }

    /// Construct an [`EXIT_TRANSIENT`] error.
    pub fn transient(message: impl Into<String>) -> Self {
        Self::new(EXIT_TRANSIENT, message)
    }

    /// Construct an [`EXIT_TIMEOUT`] error.
    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(EXIT_TIMEOUT, message)
    }
}

impl fmt::Display for ExitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ExitError {}

impl From<ExitError> for (u8, String) {
    fn from(err: ExitError) -> Self {
        (err.code, err.message)
    }
}

/// Backward-compatible alias for [`ExitError`].
pub type ConfigError = ExitError;

/// Resolve the `anthropic-version` header from CLI flag, `ANTHROPIC_VERSION` env var, or default [`ANTHROPIC_VERSION`].
pub fn resolve_anthropic_version(
    cli: Option<&str>,
    get_env: impl Fn(&str) -> Option<String>,
) -> String {
    cli.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| get_env("ANTHROPIC_VERSION"))
        .unwrap_or_else(|| ANTHROPIC_VERSION.to_owned())
}

/// Read an environment variable, returning `None` if unset or whitespace-only.
pub fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Return the first non-empty environment variable from `names`.
pub fn env_first(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| env_non_empty(n))
}

/// Read all UTF-8 text from `stdin` verbatim when piped, or return an empty string if a TTY.
///
/// # Errors
///
/// Returns `(EXIT_RUNTIME, msg)` on I/O or invalid UTF-8 errors.
pub fn read_stdin_if_piped() -> Result<String, (u8, String)> {
    if io::stdin().is_terminal() {
        return Ok(String::new());
    }
    let mut buf = String::new();
    io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| (EXIT_RUNTIME, format!("failed reading stdin: {e}")))?;
    Ok(buf)
}

/// Resolve the effective base URL (`explicit` > `LLMUTILS_BASE_URL` > provider env > default).
pub fn resolve_base_url<F>(
    provider: Provider,
    explicit: Option<&str>,
    allow_insecure_http: bool,
    lookup_env: F,
) -> Result<String, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    let raw = explicit
        .map(str::to_owned)
        .or_else(|| lookup_env("LLMUTILS_BASE_URL"))
        .or_else(|| lookup_env(provider.default_base_url_env()))
        .unwrap_or_else(|| provider.default_base_url().to_owned());
    validate_base_url(&raw, allow_insecure_http)
}

/// Validate that `raw` is `https://` (or loopback `http://`, unless `allow_insecure_http` is set).
pub fn validate_base_url(raw: &str, allow_insecure_http: bool) -> Result<String, ConfigError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        ensure_non_empty_host(rest, trimmed)?;
        return Ok(trimmed.to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let host = extract_host(rest)?;
        if allow_insecure_http || is_loopback_host(host) {
            return Ok(trimmed.to_owned());
        }
        return Err(ConfigError::usage(format!(
            "refusing insecure http:// URL '{trimmed}'; use https:// or pass --allow-insecure-http"
        )));
    }
    Err(ConfigError::usage(format!(
        "invalid base URL '{trimmed}' (must start with https:// or http://)"
    )))
}

fn ensure_non_empty_host(rest: &str, full: &str) -> Result<(), ConfigError> {
    extract_host(rest)
        .map(|_| ())
        .map_err(|_| ConfigError::usage(format!("invalid base URL '{full}': missing host")))
}

fn extract_host(rest: &str) -> Result<&str, ConfigError> {
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(ConfigError::usage("invalid base URL: missing host"));
    }
    if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed
            .find(']')
            .ok_or_else(|| ConfigError::usage("invalid IPv6 host in base URL"))?;
        return Ok(&authority[..=end + 1]);
    }
    Ok(authority.split(':').next().unwrap_or(""))
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

/// Resolve an optional API key (returns `Ok(None)` for public/local endpoints unless explicitly required).
pub fn resolve_optional_api_key<F>(
    provider: Provider,
    key_env: Option<&str>,
    key_file: Option<&Path>,
    lookup_env: F,
) -> Result<Option<String>, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    if let Some(path) = key_file {
        return read_key_file(path).map(Some);
    }
    if let Some(var) = key_env {
        return lookup_env(var)
            .map(Some)
            .ok_or_else(|| ConfigError::auth(format!("API key env var '{var}' is not set or empty")));
    }
    let fallback = provider.default_api_key_env();
    Ok(lookup_env("LLMUTILS_API_KEY").or_else(|| lookup_env(fallback)))
}

/// Resolve a required API key, returning [`EXIT_AUTH`] if none is configured.
pub fn resolve_api_key<F>(
    provider: Provider,
    key_env: Option<&str>,
    key_file: Option<&Path>,
    lookup_env: F,
) -> Result<String, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    let fallback = provider.default_api_key_env();
    resolve_optional_api_key(provider, key_env, key_file, lookup_env)?.ok_or_else(|| {
        ConfigError::auth(format!(
            "missing API key: set LLMUTILS_API_KEY or {fallback}, or pass --api-key-file"
        ))
    })
}

fn read_key_file(path: &Path) -> Result<String, ConfigError> {
    let content = fs::read_to_string(path)
        .map_err(|err| ConfigError::auth(format!("failed to read '{}': {err}", path.display())))?;
    let key = content.trim();
    if key.is_empty() {
        return Err(ConfigError::auth(format!("API key file '{}' is empty", path.display())));
    }
    Ok(key.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_https_and_loopback_http() {
        assert_eq!(
            validate_base_url("https://api.openai.com/v1/", false).unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            validate_base_url("http://localhost:11434/v1/", false).unwrap(),
            "http://localhost:11434/v1"
        );
        assert!(validate_base_url("http://127.0.0.1:8080/v1", false).is_ok());
        assert!(validate_base_url("http://[::1]:8080/v1", false).is_ok());
        assert!(validate_base_url("http://example.com/v1", false).is_err());
        assert!(validate_base_url("http://example.com/v1", true).is_ok());
    }

    #[test]
    fn resolves_api_key_precedence() {
        let env = |name: &str| match name {
            "LLMUTILS_API_KEY" => Some("llmutils-key".to_owned()),
            "OPENAI_API_KEY" => Some("openai-key".to_owned()),
            "CUSTOM_KEY" => Some("custom-key".to_owned()),
            _ => None,
        };
        assert_eq!(resolve_api_key(Provider::OpenAi, None, None, env).unwrap(), "llmutils-key");
        assert_eq!(resolve_api_key(Provider::OpenAi, Some("CUSTOM_KEY"), None, env).unwrap(), "custom-key");
        assert_eq!(resolve_api_key(Provider::Anthropic, None, None, |_| None).unwrap_err().code, EXIT_AUTH);
    }

    #[test]
    fn resolves_base_url_precedence() {
        let env = |name: &str| match name {
            "OPENAI_BASE_URL" => Some("http://localhost:11434/v1/".to_owned()),
            "ANTHROPIC_BASE_URL" => Some("https://proxy.example.com/v1".to_owned()),
            _ => None,
        };
        assert_eq!(
            resolve_base_url(Provider::OpenAi, None, false, env).unwrap(),
            "http://localhost:11434/v1"
        );
        assert_eq!(
            resolve_base_url(Provider::Anthropic, None, false, env).unwrap(),
            "https://proxy.example.com/v1"
        );
        assert_eq!(
            resolve_base_url(Provider::OpenAi, Some("https://custom.test/v1"), false, env).unwrap(),
            "https://custom.test/v1"
        );
    }
}
