use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{EXIT_OK, EXIT_RUNTIME, EXIT_USAGE, env_first};
use llmutils::flags::render_model_flags;

const HELP: &str = "\
Usage: lflags [OPTIONS] <MODEL>

Generate a flags file (compatible with -K/--flags) for <MODEL>, optionally inspecting `lmodels --raw` JSON on stdin.

Options:
  -p, --provider <PROTOCOL>   Include --provider in generated flags [env: LLMUTILS_PROVIDER]
      --base-url <URL>        Include --base-url in generated flags [env: LLMUTILS_BASE_URL, OPENAI_BASE_URL]
  -h, --help                  Print help
  -V, --version               Print version";

#[derive(Default)]
struct Args {
    model: Option<String>,
    provider: Option<String>,
    base_url: Option<String>,
}

enum Action { Help, Version, Run(Args) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lflags: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lflags {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run(a) => a,
    };
    let model = args.model.ok_or_else(|| (EXIT_USAGE, "missing <MODEL>".to_owned()))?;
    let provider = args.provider.or_else(|| env_first(&["LLMUTILS_PROVIDER", "LCHAT_PROVIDER"]));
    let base_url = args
        .base_url
        .or_else(|| env_first(&["LLMUTILS_BASE_URL", "LCHAT_BASE_URL", "OPENAI_BASE_URL"]));
    let stdin_json = read_stdin_if_piped()?;
    let json_opt = (!stdin_json.trim().is_empty()).then_some(stdin_json.as_str());
    let rendered = render_model_flags(json_opt, &model, provider.as_deref(), base_url.as_deref())
        .map_err(|m| (EXIT_RUNTIME, m))?;
    let mut out = io::stdout().lock();
    match out.write_all(rendered.as_bytes()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err((EXIT_RUNTIME, format!("write failed: {e}"))),
    }
}

fn read_stdin_if_piped() -> Result<String, (u8, String)> {
    if io::stdin().is_terminal() {
        return Ok(String::new());
    }
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf).map_err(|e| (EXIT_RUNTIME, format!("failed reading stdin: {e}")))?;
    Ok(buf)
}

fn parse_args() -> Result<Action, (u8, String)> {
    let mut parser = lexopt::Parser::from_env();
    let mut args = Args::default();
    while let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? {
        match arg {
            Short('h') | Long("help") => return Ok(Action::Help),
            Short('V') | Long("version") => return Ok(Action::Version),
            Short('p') | Long("provider") => args.provider = Some(next_str(&mut parser)?),
            Long("base-url") => args.base_url = Some(next_str(&mut parser)?),
            Value(v) if args.model.is_none() => args.model = Some(v.string().map_err(|e| (EXIT_USAGE, e.to_string()))?),
            _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
        }
    }
    Ok(Action::Run(args))
}

fn next_str(parser: &mut lexopt::Parser) -> Result<String, (u8, String)> {
    parser.value().map_err(|e| (EXIT_USAGE, e.to_string()))?.string().map_err(|e| (EXIT_USAGE, e.to_string()))
}
