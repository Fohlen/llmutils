use std::fmt;
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::Path;

pub const EXIT_OK: u8 = 0;
pub const EXIT_RUNTIME: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
pub const EXIT_AUTH: u8 = 3;
pub const EXIT_TRANSIENT: u8 = 4;
pub const EXIT_TIMEOUT: u8 = 5;

pub const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    OpenAi,
    Anthropic,
}

impl Provider {
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "openai" => Ok(Self::OpenAi),
            "anthropic" => Ok(Self::Anthropic),
            other => Err(ConfigError::usage(format!(
                "unsupported provider '{other}' (expected 'openai' or 'anthropic')"
            ))),
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
        }
    }

    pub fn default_api_key_env(self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_API_KEY",
            Self::Anthropic => "ANTHROPIC_API_KEY",
        }
    }

    pub fn default_base_url_env(self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_BASE_URL",
            Self::Anthropic => "ANTHROPIC_BASE_URL",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub code: u8,
    pub message: String,
}

impl ConfigError {
    pub fn usage(message: impl Into<String>) -> Self {
        Self { code: EXIT_USAGE, message: message.into() }
    }

    pub fn auth(message: impl Into<String>) -> Self {
        Self { code: EXIT_AUTH, message: message.into() }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

pub fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

pub fn env_first(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| env_non_empty(n))
}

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
