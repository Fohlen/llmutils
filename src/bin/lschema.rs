use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};
use llmutils::openresponses::{attach_json_schema, derive_schema_name, parse_or_wrap_input};
use serde_json::Value;

const HELP: &str = "\
Usage: lschema [OPTIONS] <SCHEMA_FILE>

Attach a JSON Schema (Open Responses text.format) to stdin text or an Open Responses request JSON.

Options:
      --name <NAME>   Override schema name (default: schema title or filename)
      --no-strict     Set strict: false on json_schema format
  -p, --pretty        Pretty-print JSON output
  -h, --help          Print help
  -V, --version       Print version";

#[derive(Default)]
struct Args {
    schema_file: Option<PathBuf>,
    name: Option<String>,
    no_strict: bool,
    pretty: bool,
}

enum Action { Help, Version, Run(Args) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lschema: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lschema {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run(a) => a,
    };
    let path = args.schema_file.ok_or_else(|| (EXIT_USAGE, "missing <SCHEMA_FILE>".to_owned()))?;
    let raw_schema = fs::read_to_string(&path)
        .map_err(|e| (EXIT_RUNTIME, format!("failed reading '{}': {e}", path.display())))?;
    let schema: Value = serde_json::from_str(&raw_schema)
        .map_err(|e| (EXIT_USAGE, format!("invalid JSON schema '{}': {e}", path.display())))?;
    let name = args.name.unwrap_or_else(|| derive_schema_name(&path, &schema));
    let mut req = parse_or_wrap_input(&read_stdin_if_piped()?);
    attach_json_schema(&mut req, &name, !args.no_strict, schema).map_err(|m| (EXIT_USAGE, m))?;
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
    let mut args = Args::default();
    while let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? {
        match arg {
            Short('h') | Long("help") => return Ok(Action::Help),
            Short('V') | Long("version") => return Ok(Action::Version),
            Long("name") => {
                args.name = Some(parser.value().map_err(|e| (EXIT_USAGE, e.to_string()))?
                    .string().map_err(|e| (EXIT_USAGE, e.to_string()))?);
            }
            Long("no-strict") => args.no_strict = true,
            Short('p') | Long("pretty") => args.pretty = true,
            Value(v) if args.schema_file.is_none() => args.schema_file = Some(PathBuf::from(v)),
            _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
        }
    }
    Ok(Action::Run(args))
}
