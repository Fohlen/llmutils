use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::attach::{DEFAULT_MAX_BYTES, append_attachment_parts, file_to_content_part};
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};
use llmutils::openresponses::parse_or_wrap_input;
use serde_json::Value;

const HELP: &str = "\
Usage: lattach [OPTIONS] <FILE...>

Attach text/code documents, images (PNG/JPEG/WebP/GIF), or PDFs to an Open Responses JSON request.

Options:
      --max-bytes <N>   Max bytes per file [default: 20971520]
  -p, --pretty          Pretty-print JSON output
  -h, --help            Print help
  -V, --version         Print version";

struct Args {
    files: Vec<PathBuf>,
    max_bytes: u64,
    pretty: bool,
}

enum Action { Help, Version, Run(Args) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lattach: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lattach {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run(a) => a,
    };
    if args.files.is_empty() {
        return Err((EXIT_USAGE, "missing <FILE...>: pass at least one file path".to_owned()));
    }
    let mut parts = Vec::with_capacity(args.files.len());
    for path in &args.files {
        parts.push(file_to_content_part(path, args.max_bytes).map_err(|m| (EXIT_RUNTIME, m))?);
    }
    let mut req = parse_or_wrap_input(&read_stdin_if_piped()?);
    append_attachment_parts(&mut req, parts).map_err(|m| (EXIT_USAGE, m))?;
    write_json(&Value::Object(req), args.pretty)
}

fn read_stdin_if_piped() -> Result<String, (u8, String)> {
    if io::stdin().is_terminal() {
        return Ok(String::new());
    }
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf).map_err(|e| (EXIT_RUNTIME, format!("failed reading stdin: {e}")))?;
    Ok(buf)
}

fn write_json(val: &Value, pretty: bool) -> Result<(), (u8, String)> {
    let rendered = if pretty { serde_json::to_string_pretty(val) } else { serde_json::to_string(val) }
        .map_err(|e| (EXIT_RUNTIME, format!("serialize failed: {e}")))?;
    let mut out = io::stdout().lock();
    match writeln!(out, "{rendered}") {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err((EXIT_RUNTIME, format!("write failed: {e}"))),
    }
}

fn parse_args() -> Result<Action, (u8, String)> {
    let mut parser = lexopt::Parser::from_env();
    let mut args = Args { files: Vec::new(), max_bytes: DEFAULT_MAX_BYTES, pretty: false };
    while let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? {
        match arg {
            Short('h') | Long("help") => return Ok(Action::Help),
            Short('V') | Long("version") => return Ok(Action::Version),
            Long("max-bytes") => {
                let s = parser.value().map_err(|e| (EXIT_USAGE, e.to_string()))?
                    .string().map_err(|e| (EXIT_USAGE, e.to_string()))?;
                args.max_bytes = s.parse::<u64>().map_err(|_| (EXIT_USAGE, "invalid --max-bytes".to_owned()))?;
            }
            Short('p') | Long("pretty") => args.pretty = true,
            Value(v) => args.files.push(PathBuf::from(v)),
            _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
        }
    }
    Ok(Action::Run(args))
}
