use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{
    ConfigError, EXIT_OK, EXIT_USAGE, Provider, env_first, env_non_empty, resolve_base_url,
    resolve_optional_api_key,
};
use llmutils::flags::expand_env_args;
use llmutils::http::{HttpClient, format_dry_run, provider_headers};
use serde_json::{Map, Value, json};

const HELP: &str = "\
Usage: lembed [OPTIONS] [TEXT...]

Send text (stdin and/or args) to an OpenAI-compatible /embeddings endpoint and write raw JSON to stdout.

Options:
  -K, --flags <FILE>           Load flags from file [env: LLMUTILS_FLAGS]
  -m, --model <MODEL>          Embedding model ID [env: LEMBED_MODEL, LLMUTILS_MODEL]
      --base-url <URL>         API base URL [env: LLMUTILS_BASE_URL, OPENAI_BASE_URL]
      --api-key-env <VAR>      Env var containing API key
      --api-key-file <PATH>    File containing API key [env: LLMUTILS_API_KEY_FILE]
      --dimensions <N>         Output vector dimensions (optional)
      --encoding-format <FMT>  float | base64 (optional)
      --lines                  Split stdin lines into a batch input array
      --timeout <SECS>         Request timeout in seconds [default: 60, env: LLMUTILS_TIMEOUT]
      --retries <N>            Max retries on transient errors [default: 3, env: LLMUTILS_RETRIES]
      --allow-insecure-http    Allow http:// for non-localhost URLs
      --dry-run                Print sanitized HTTP request to stderr and exit
  -v, --verbose                Log retry diagnostics to stderr
  -h, --help                   Print help
  -V, --version                Print version";

#[derive(Default)]
struct Args {
    model: Option<String>,
    base_url: Option<String>,
    api_key_env: Option<String>,
    api_key_file: Option<PathBuf>,
    dimensions: Option<u32>,
    encoding_format: Option<String>,
    lines: bool,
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
            if !msg.is_empty() { eprintln!("lembed: {msg}"); }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lembed {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run(a) => *a,
    };
    execute(args)
}

fn execute(args: Args) -> Result<(), (u8, String)> {
    let model = args.model.or_else(|| env_first(&["LEMBED_MODEL", "LLMUTILS_MODEL", "LCHAT_MODEL"]))
        .ok_or_else(|| (EXIT_USAGE, "missing model: pass -m/--model or set LEMBED_MODEL".to_owned()))?;
    let input = resolve_input(&args.text_parts, args.lines)?;
    let base_url = resolve_base_url(Provider::OpenAi, args.base_url.as_deref(), args.allow_insecure_http, env_non_empty).map_err(cfg_err)?;
    let key_file = args.api_key_file.or_else(|| env_first(&["LLMUTILS_API_KEY_FILE", "LCHAT_API_KEY_FILE"]).map(PathBuf::from));
    let api_key = resolve_optional_api_key(Provider::OpenAi, args.api_key_env.as_deref(), key_file.as_deref(), env_non_empty).map_err(cfg_err)?;
    let url = format!("{base_url}/embeddings");
    let headers = provider_headers(Provider::OpenAi, api_key.as_deref());
    let body = build_body(&model, input, args.dimensions, args.encoding_format.as_deref());
    if args.dry_run {
        eprint!("{}", format_dry_run("POST", &url, &headers, Some(&body)));
        return Ok(());
    }
    let timeout = args.timeout.or_else(|| parse_env_num(&["LLMUTILS_TIMEOUT", "LCHAT_TIMEOUT"])).unwrap_or(60);
    let retries = args.retries.or_else(|| parse_env_num(&["LLMUTILS_RETRIES", "LCHAT_RETRIES"])).unwrap_or(3);
    let mut stdout = io::stdout().lock();
    HttpClient::new(timeout, retries, args.verbose)
        .post_json_stream(&url, &headers, &body, &mut stdout)
        .map_err(|e| (e.code, e.message))
}

fn build_body(model: &str, input: Value, dimensions: Option<u32>, encoding: Option<&str>) -> String {
    let mut obj = Map::new();
    obj.insert("model".into(), json!(model));
    obj.insert("input".into(), input);
    if let Some(d) = dimensions { obj.insert("dimensions".into(), json!(d)); }
    if let Some(fmt) = encoding { obj.insert("encoding_format".into(), json!(fmt)); }
    Value::Object(obj).to_string()
}

fn resolve_input(parts: &[String], lines_mode: bool) -> Result<Value, (u8, String)> {
    let stdin = read_stdin_if_piped()?;
    if lines_mode {
        let mut items: Vec<Value> = stdin.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| json!(l)).collect();
        items.extend(parts.iter().filter(|p| !p.trim().is_empty()).map(|p| json!(p)));
        if items.is_empty() {
            return Err((EXIT_USAGE, "missing input: pass text arguments or pipe via stdin".to_owned()));
        }
        return Ok(Value::Array(items));
    }
    let arg_text = parts.join(" ");
    match (stdin.trim().is_empty(), arg_text.trim().is_empty()) {
        (true, true) => Err((EXIT_USAGE, "missing input: pass text arguments or pipe via stdin".to_owned())),
        (false, true) => Ok(json!(stdin.trim_end())),
        (true, false) => Ok(json!(arg_text)),
        (false, false) => Ok(json!(format!("{}\n\n{arg_text}", stdin.trim_end()))),
    }
}

fn read_stdin_if_piped() -> Result<String, (u8, String)> {
    if io::stdin().is_terminal() { return Ok(String::new()); }
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf).map_err(|e| (EXIT_USAGE, format!("failed reading stdin: {e}")))?;
    Ok(buf)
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
        Long("dimensions") => args.dimensions = Some(next_num(parser, "--dimensions")?),
        Long("encoding-format") => args.encoding_format = Some(next_str(parser)?),
        Long("lines") => args.lines = true,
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

fn next_str(parser: &mut lexopt::Parser) -> Result<String, (u8, String)> {
    parser.value().map_err(|e| (EXIT_USAGE, e.to_string()))?.string().map_err(|e| (EXIT_USAGE, e.to_string()))
}

fn next_num<T: std::str::FromStr>(parser: &mut lexopt::Parser, flag: &str) -> Result<T, (u8, String)> {
    next_str(parser)?.parse::<T>().map_err(|_| (EXIT_USAGE, format!("invalid numeric value for {flag}")))
}

fn parse_env_num<T: std::str::FromStr>(names: &[&str]) -> Option<T> {
    env_first(names)?.parse::<T>().ok()
}

fn cfg_err(err: ConfigError) -> (u8, String) { (err.code, err.message) }
