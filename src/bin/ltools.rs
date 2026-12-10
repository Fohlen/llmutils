use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};
use llmutils::openresponses::parse_or_wrap_input;
use llmutils::tools::{
    append_input_item, attach_tools_value, make_function_call_item, make_function_output_item,
};
use serde_json::Value;

const HELP: &str = "\
Usage: ltools [OPTIONS] [TOOL_FILE...]

Attach tool definitions (`tools[]`) or append function call / output items to an Open Responses JSON request.

Options:
      --call <ID> <NAME> <ARGS>   Append a function_call item to input[]
      --result <ID> <OUTPUT>      Append a function_call_output item to input[]
  -p, --pretty                    Pretty-print JSON output
  -h, --help                      Print help
  -V, --version                   Print version";

#[derive(Default)]
struct Args {
    files: Vec<PathBuf>,
    calls: Vec<(String, String, String)>,
    results: Vec<(String, String)>,
    pretty: bool,
}

enum Action { Help, Version, Run(Args) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("ltools: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("ltools {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run(a) => a,
    };
    if args.files.is_empty() && args.calls.is_empty() && args.results.is_empty() {
        return Err((EXIT_USAGE, "pass at least one <TOOL_FILE>, --call, or --result".to_owned()));
    }
    let mut req = parse_or_wrap_input(&read_stdin_if_piped()?);
    for path in &args.files {
        let raw = fs::read_to_string(path)
            .map_err(|e| (EXIT_RUNTIME, format!("failed reading '{}': {e}", path.display())))?;
        let val: Value = serde_json::from_str(&raw)
            .map_err(|e| (EXIT_USAGE, format!("invalid JSON in '{}': {e}", path.display())))?;
        attach_tools_value(&mut req, val).map_err(|m| (EXIT_USAGE, m))?;
    }
    for (id, name, arguments) in &args.calls {
        append_input_item(&mut req, make_function_call_item(id, name, arguments)).map_err(|m| (EXIT_USAGE, m))?;
    }
    for (id, output) in &args.results {
        append_input_item(&mut req, make_function_output_item(id, output)).map_err(|m| (EXIT_USAGE, m))?;
    }
    write_json(&Value::Object(req), args.pretty)
}

fn read_stdin_if_piped() -> Result<String, (u8, String)> {
    if io::stdin().is_terminal() { return Ok(String::new()); }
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
            Long("call") => args.calls.push((next_str(&mut parser)?, next_str(&mut parser)?, next_str(&mut parser)?)),
            Long("result") => args.results.push((next_str(&mut parser)?, next_str(&mut parser)?)),
            Short('p') | Long("pretty") => args.pretty = true,
            Value(v) => args.files.push(PathBuf::from(v)),
            _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
        }
    }
    Ok(Action::Run(args))
}

fn next_str(parser: &mut lexopt::Parser) -> Result<String, (u8, String)> {
    parser.value().map_err(|e| (EXIT_USAGE, e.to_string()))?.string().map_err(|e| (EXIT_USAGE, e.to_string()))
}
