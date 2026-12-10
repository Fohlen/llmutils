//! # `llmutils`
//!
//! A Unix coreutils-like collection of small, focused, stateless, composable Rust
//! utilities for interacting with Large Language Models over standard streams.
//!
//! ## Architecture
//!
//! Request builders compose a canonical **Open Responses** JSON document
//! ([`providers::openresponses`]), which [`providers::compile_request`] translates
//! into provider wire formats ([`providers::openai`], [`providers::anthropic`]).
//! Transport binaries (`lchat`, `lembed`, `ldecide`, `lmodels`) write raw provider
//! JSON/SSE verbatim to `stdout`, and pure filter binaries (`ltext`, `lthink`,
//! `lmeta`, `lcalls`) extract structured slices from any supported provider stream.
//!
//! | Category | Binaries |
//! |---|---|
//! | Discovery & profiles | `lmodels`, `lflags` |
//! | Request builders | `lmsg`, `lattach`, `lschema`, `ltools` |
//! | API transports | `lchat`, `lembed`, `ldecide` |
//! | Stream/JSON filters | `ltext`, `lthink`, `lmeta`, `lcalls` |
//!
//! ## Exit Codes
//!
//! All binaries follow a uniform exit-code contract defined in [`config`]:
//! - `0` ([`config::EXIT_OK`]) — success
//! - `1` ([`config::EXIT_RUNTIME`]) — runtime / I/O / non-retryable HTTP error
//! - `2` ([`config::EXIT_USAGE`]) — invalid CLI flags or malformed input
//! - `3` ([`config::EXIT_AUTH`]) — missing or rejected API credentials (`401`/`403`)
//! - `4` ([`config::EXIT_TRANSIENT`]) — transient error after retry exhaustion (`429`/`5xx`)
//! - `5` ([`config::EXIT_TIMEOUT`]) — request timeout
//!
//! ## Example: Composing and Compiling a Request
//!
//! ```
//! use llmutils::providers::{ChatProtocol, RequestOverrides, compile_request, openresponses};
//! use serde_json::{Value, json};
//!
//! let mut doc = openresponses::parse_or_wrap_input("Summarize this diff.");
//! openresponses::append_message(&mut doc, "system", "Be concise.").unwrap();
//! openresponses::attach_json_schema(&mut doc, "summary", true, json!({
//!     "type": "object",
//!     "properties": { "summary": { "type": "string" } },
//!     "required": ["summary"],
//!     "additionalProperties": false
//! })).unwrap();
//!
//! let overrides = RequestOverrides {
//!     model: Some("gpt-4o-mini".into()),
//!     system: None,
//!     temperature: None,
//!     max_tokens: None,
//!     reasoning_effort: None,
//!     stream: false,
//! };
//! let compiled = compile_request(
//!     ChatProtocol::OpenAiChat,
//!     &Value::Object(doc).to_string(),
//!     &overrides,
//! ).unwrap();
//! assert!(compiled.body.contains("\"response_format\""));
//! ```

#![warn(missing_docs)]

pub mod attach;
pub mod calls;
pub mod config;
pub mod extract;
pub mod flags;
#[cfg(feature = "http")]
pub mod http;
pub mod meta;
pub mod models;
pub mod providers;
mod sse;
pub mod tools;

pub use config::ExitError;
