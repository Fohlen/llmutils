use std::io::{self, BufReader, Write};
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::calls::extract_calls;
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};

const HELP: &str = "\
Usage: lcalls [OPTIONS]

Extract tool/function calls as JSONL (`{\"call_id\",\"name\",\"arguments\"}`) from raw LLM JSON or SSE on stdin.

Options:
  -p, --pretty        Pretty-print each tool call JSON object
  -h, --help          Print help
  -V, --version       Print version";

enum Action { Help, Version, Run { pretty: bool } }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() { eprintln!("lcalls: {msg}"); }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let pretty = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lcalls {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run { pretty } => pretty,
    };
    let stdin = BufReader::new(io::stdin().lock());
    let calls = extract_calls(stdin).map_err(|m| (EXIT_RUNTIME, m))?;
    let mut stdout = io::stdout().lock();
    for call in calls {
        let val = call.to_json();
        let line = if pretty { serde_json::to_string_pretty(&val) } else { serde_json::to_string(&val) }
            .map_err(|e| (EXIT_RUNTIME, format!("serialize failed: {e}")))?;
        match writeln!(stdout, "{line}") {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
            Err(e) => return Err((EXIT_RUNTIME, format!("write failed: {e}"))),
        }
    }
    Ok(())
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
