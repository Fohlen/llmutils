use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};
use llmutils::openresponses::{append_message, parse_existing_request, parse_or_wrap_input};
use serde_json::{Map, Value};

const HELP: &str = "\
Usage: lmsg [OPTIONS] [TEXT...]

Append a message (or set instructions) on an Open Responses JSON request.

Options:
  -r, --role <ROLE>   user | assistant | system | developer [default: user]
  -f, --file <PATH>   Read message text from file
  -p, --pretty        Pretty-print JSON output
  -h, --help          Print help
  -V, --version       Print version";

#[derive(Default)]
struct Args {
    role: Option<String>,
    file: Option<PathBuf>,
    pretty: bool,
    text_parts: Vec<String>,
}

enum Action { Help, Version, Run(Args) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lmsg: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lmsg {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run(a) => a,
    };
    let role = args.role.as_deref().unwrap_or("user");
    let stdin_text = read_stdin_if_piped()?;
    let (mut req, msg_text) = resolve_inputs(&args, &stdin_text)?;
    append_message(&mut req, role, &msg_text).map_err(|m| (EXIT_USAGE, m))?;
    write_json(&Value::Object(req), args.pretty)
}

fn resolve_inputs(args: &Args, stdin_text: &str) -> Result<(Map<String, Value>, String), (u8, String)> {
    let explicit = if let Some(path) = &args.file {
        let s = fs::read_to_string(path)
            .map_err(|e| (EXIT_RUNTIME, format!("failed reading '{}': {e}", path.display())))?;
        Some(s.trim_end().to_owned())
    } else if !args.text_parts.is_empty() {
        Some(args.text_parts.join(" "))
    } else {
        None
    };

    if let Some(text) = explicit {
        return Ok((parse_or_wrap_input(stdin_text), text));
    }
    if parse_existing_request(stdin_text).is_some() || stdin_text.trim().is_empty() {
        return Err((EXIT_USAGE, "missing message text: pass arguments, -f/--file, or plain text via stdin".to_owned()));
    }
    Ok((Map::new(), stdin_text.trim_end().to_owned()))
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
    let mut args = Args::default();
    while let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? {
        match arg {
            Short('h') | Long("help") => return Ok(Action::Help),
            Short('V') | Long("version") => return Ok(Action::Version),
            Short('r') | Long("role") => args.role = Some(next_str(&mut parser)?),
            Short('f') | Long("file") => args.file = Some(PathBuf::from(next_str(&mut parser)?)),
            Short('p') | Long("pretty") => args.pretty = true,
            Value(v) => args.text_parts.push(v.string().map_err(|e| (EXIT_USAGE, e.to_string()))?),
            _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
        }
    }
    Ok(Action::Run(args))
}

fn next_str(parser: &mut lexopt::Parser) -> Result<String, (u8, String)> {
    parser.value().map_err(|e| (EXIT_USAGE, e.to_string()))?.string().map_err(|e| (EXIT_USAGE, e.to_string()))
}
