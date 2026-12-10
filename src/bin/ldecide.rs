use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{
    ConfigError, EXIT_OK, EXIT_RUNTIME, EXIT_USAGE, Provider, env_non_empty, resolve_base_url,
    resolve_optional_api_key,
};
use llmutils::flags::expand_env_args;
use llmutils::http::{HttpClient, format_dry_run, provider_headers};
use serde_json::{Value, json};

const DEFAULT_MODEL: &str = "gpt-6-luna";

const HELP: &str = "\
Usage: ldecide [OPTIONS] [TEXT...]

Evaluate predicate, choice, or score questions via POST /decisions and write raw JSON to stdout.

Options:
  -K, --flags <FILE>                  Load flags from file [env: LCHAT_FLAGS]
  -m, --model <MODEL>                 Decision model [default: gpt-6-luna, env: LDECIDE_MODEL]
      --base-url <URL>                API base URL [env: LCHAT_BASE_URL, OPENAI_BASE_URL]
      --api-key-env <VAR>             Env var containing API key
      --api-key-file <PATH>           File containing API key [env: LCHAT_API_KEY_FILE]
      --predicate <INSTRUCTIONS>      Add a predicate (true/false probability) question
      --choice <A,B,...> <INSTR>      Add a choice question (comma-separated options)
      --score <L1,L2,...> <INSTR>     Add a score question (comma-separated levels)
      --questions <FILE>              Load questions JSON array from file
      --timeout <SECS>                Request timeout in seconds [default: 60]
      --retries <N>                   Max retries on transient errors [default: 3]
      --allow-insecure-http           Allow http:// for non-localhost URLs
      --dry-run                       Print sanitized HTTP request to stderr and exit
  -v, --verbose                       Log retry diagnostics to stderr
  -h, --help                          Print help
  -V, --version                       Print version";

#[derive(Default)]
struct Args {
    model: Option<String>,
    base_url: Option<String>,
    api_key_env: Option<String>,
    api_key_file: Option<PathBuf>,
    questions: Vec<Value>,
    questions_file: Option<PathBuf>,
    timeout: Option<u64>,
    retries: Option<u32>,
    allow_insecure_http: bool,
    dry_run: bool,
    verbose: bool,
    text_parts: Vec<String>,
}

enum Action { Help, Version, Run(Box<Args>) }
enum Step { Continue, Done, Early(Action) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() { eprintln!("ldecide: {msg}"); }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    match parse_args()? {
        Action::Help => { println!("{HELP}"); Ok(()) }
        Action::Version => { println!("ldecide {}", env!("CARGO_PKG_VERSION")); Ok(()) }
        Action::Run(a) => execute(*a),
    }
}

fn execute(mut args: Args) -> Result<(), (u8, String)> {
    if let Some(path) = &args.questions_file {
        args.questions.extend(load_questions_file(path)?);
    }
    if args.questions.is_empty() {
        return Err((EXIT_USAGE, "missing questions: pass --predicate, --choice, --score, or --questions".to_owned()));
    }
    let model = args.model.or_else(|| env_non_empty("LDECIDE_MODEL")).unwrap_or_else(|| DEFAULT_MODEL.to_owned());
    let input = resolve_input(&args.text_parts)?;
    let base_url = resolve_base_url(Provider::OpenAi, args.base_url.as_deref(), args.allow_insecure_http, env_non_empty).map_err(cfg_err)?;
    let key_file = args.api_key_file.or_else(|| env_non_empty("LCHAT_API_KEY_FILE").map(PathBuf::from));
    let api_key = resolve_optional_api_key(Provider::OpenAi, args.api_key_env.as_deref(), key_file.as_deref(), env_non_empty).map_err(cfg_err)?;
    let url = format!("{base_url}/decisions");
    let headers = provider_headers(Provider::OpenAi, api_key.as_deref());
    let body = json!({ "model": model, "input": input, "questions": args.questions }).to_string();
    if args.dry_run {
        eprint!("{}", format_dry_run("POST", &url, &headers, Some(&body)));
        return Ok(());
    }
    let timeout = args.timeout.or_else(|| parse_env_num("LCHAT_TIMEOUT")).unwrap_or(60);
    let retries = args.retries.or_else(|| parse_env_num("LCHAT_RETRIES")).unwrap_or(3);
    let mut stdout = io::stdout().lock();
    HttpClient::new(timeout, retries, args.verbose)
        .post_json_stream(&url, &headers, &body, &mut stdout)
        .map_err(|e| (e.code, e.message))
}

fn load_questions_file(path: &Path) -> Result<Vec<Value>, (u8, String)> {
    let raw = fs::read_to_string(path).map_err(|e| (EXIT_RUNTIME, format!("failed reading '{}': {e}", path.display())))?;
    let val: Value = serde_json::from_str(&raw).map_err(|e| (EXIT_USAGE, format!("invalid JSON in '{}': {e}", path.display())))?;
    val.as_array().cloned().ok_or_else(|| (EXIT_USAGE, "--questions file must contain a JSON array".to_owned()))
}

fn resolve_input(parts: &[String]) -> Result<String, (u8, String)> {
    let stdin = if io::stdin().is_terminal() {
        String::new()
    } else {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf).map_err(|e| (EXIT_USAGE, format!("failed reading stdin: {e}")))?;
        buf
    };
    let arg_text = parts.join(" ");
    match (stdin.trim().is_empty(), arg_text.trim().is_empty()) {
        (true, true) => Err((EXIT_USAGE, "missing input: pass text arguments or pipe via stdin".to_owned())),
        (false, true) => Ok(stdin.trim_end().to_owned()),
        (true, false) => Ok(arg_text),
        (false, false) => Ok(format!("{}\n\n{arg_text}", stdin.trim_end())),
    }
}

fn parse_csv_items(raw: &str, flag: &str) -> Result<Vec<String>, (u8, String)> {
    let items: Vec<String> = raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
    if items.len() < 2 {
        return Err((EXIT_USAGE, format!("{flag} requires at least 2 comma-separated values")));
    }
    Ok(items)
}

fn parse_args() -> Result<Action, (u8, String)> {
    let mut parser = lexopt::Parser::from_iter(expand_env_args().map_err(cfg_err)?);
    let mut args = Args::default();
    loop {
        match parse_next_arg(&mut parser, &mut args)? {
            Step::Continue => {}
            Step::Done => return Ok(Action::Run(Box::new(args))),
            Step::Early(action) => return Ok(action),
        }
    }
}

fn parse_next_arg(parser: &mut lexopt::Parser, args: &mut Args) -> Result<Step, (u8, String)> {
    let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? else { return Ok(Step::Done); };
    match arg {
        Short('h') | Long("help") => return Ok(Step::Early(Action::Help)),
        Short('V') | Long("version") => return Ok(Step::Early(Action::Version)),
        Short('m') | Long("model") => args.model = Some(next_str(parser)?),
        Long("base-url") => args.base_url = Some(next_str(parser)?),
        Long("api-key-env") => args.api_key_env = Some(next_str(parser)?),
        Long("api-key-file") => args.api_key_file = Some(PathBuf::from(next_str(parser)?)),
        Long("predicate" | "choice" | "score" | "questions") => {
            let name = match arg { Long(s) => s.to_owned(), _ => unreachable!() };
            parse_question_flag(&name, parser, args)?;
        }
        Long("timeout") => args.timeout = Some(next_num(parser, "--timeout")?),
        Long("retries") => args.retries = Some(next_num(parser, "--retries")?),
        Long("allow-insecure-http") => args.allow_insecure_http = true,
        Long("dry-run") => args.dry_run = true,
        Short('v') | Long("verbose") => args.verbose = true,
        Value(v) => args.text_parts.push(v.string().map_err(|e| (EXIT_USAGE, e.to_string()))?),
        _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
    }
    Ok(Step::Continue)
}

fn parse_question_flag(name: &str, parser: &mut lexopt::Parser, args: &mut Args) -> Result<(), (u8, String)> {
    match name {
        "predicate" => args.questions.push(json!({ "type": "predicate", "instructions": next_str(parser)? })),
        "choice" => {
            let choices = parse_csv_items(&next_str(parser)?, "--choice")?;
            args.questions.push(json!({ "type": "choice", "choices": choices, "instructions": next_str(parser)? }));
        }
        "score" => {
            let levels = parse_csv_items(&next_str(parser)?, "--score")?;
            args.questions.push(json!({ "type": "score", "levels": levels, "instructions": next_str(parser)? }));
        }
        _ => args.questions_file = Some(PathBuf::from(next_str(parser)?)),
    }
    Ok(())
}

fn next_str(p: &mut lexopt::Parser) -> Result<String, (u8, String)> {
    p.value().map_err(|e| (EXIT_USAGE, e.to_string()))?.string().map_err(|e| (EXIT_USAGE, e.to_string()))
}
fn next_num<T: std::str::FromStr>(p: &mut lexopt::Parser, flag: &str) -> Result<T, (u8, String)> {
    next_str(p)?.parse::<T>().map_err(|_| (EXIT_USAGE, format!("invalid numeric value for {flag}")))
}
fn parse_env_num<T: std::str::FromStr>(name: &str) -> Option<T> { env_non_empty(name)?.parse::<T>().ok() }
fn cfg_err(err: ConfigError) -> (u8, String) { (err.code, err.message) }
