use std::io::{self, BufReader, Write};
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};
use llmutils::meta::extract_meta;

const HELP: &str = "\
Usage: lmeta [OPTIONS]

Extract normalized response metadata (id, model, finish_reason, usage) as JSON from raw LLM JSON or SSE on stdin.

Options:
  -p, --pretty        Pretty-print JSON output
  -h, --help          Print help
  -V, --version       Print version";

enum Action { Help, Version, Run { pretty: bool } }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lmeta: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let pretty = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lmeta {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run { pretty } => pretty,
    };
    let stdin = BufReader::new(io::stdin().lock());
    let meta = extract_meta(stdin).map_err(|m| (EXIT_RUNTIME, m))?;
    let rendered = if pretty {
        serde_json::to_string_pretty(&meta)
    } else {
        serde_json::to_string(&meta)
    }
    .map_err(|e| (EXIT_RUNTIME, format!("serialize failed: {e}")))?;
    let mut stdout = io::stdout().lock();
    match writeln!(stdout, "{rendered}") {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err((EXIT_RUNTIME, format!("write failed: {e}"))),
    }
}

fn parse_args() -> Result<Action, (u8, String)> {
    let mut parser = lexopt::Parser::from_env();
    let mut pretty = false;
    while let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? {
        match arg {
            Short('h') | Long("help") => return Ok(Action::Help),
            Short('V') | Long("version") => return Ok(Action::Version),
            Short('p') | Long("pretty") => pretty = true,
            _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
        }
    }
    Ok(Action::Run { pretty })
}
