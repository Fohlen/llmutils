use std::io::{self, BufReader};
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};
use llmutils::extract::{ExtractMode, extract_stream};

const HELP: &str = "\
Usage: lrthink [OPTIONS]

Extract reasoning/thinking traces from raw LLM JSON or SSE output on stdin (OpenAI Chat, OpenAI Responses, Anthropic).

Options:
  -n, --no-newline    Do not append a trailing newline
  -h, --help          Print help
  -V, --version       Print version";

enum Action { Help, Version, Run { trailing_newline: bool } }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lrthink: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let trailing_newline = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lrthink {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run { trailing_newline } => trailing_newline,
    };
    let stdin = BufReader::new(io::stdin().lock());
    let mut stdout = io::stdout().lock();
    extract_stream(stdin, &mut stdout, ExtractMode::Thinking, trailing_newline)
        .map_err(|msg| (EXIT_RUNTIME, msg))
}

fn parse_args() -> Result<Action, (u8, String)> {
    let mut parser = lexopt::Parser::from_env();
    let mut trailing_newline = true;
    while let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? {
        match arg {
            Short('h') | Long("help") => return Ok(Action::Help),
            Short('V') | Long("version") => return Ok(Action::Version),
            Short('n') | Long("no-newline") => trailing_newline = false,
            _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
        }
    }
    Ok(Action::Run { trailing_newline })
}
