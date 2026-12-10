use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{
    ConfigError, EXIT_OK, EXIT_USAGE, Provider, env_first, env_non_empty, read_stdin_if_piped,
    resolve_base_url, resolve_optional_api_key,
};
use llmutils::flags::expand_env_args;
use llmutils::http::{HttpClient, format_dry_run, provider_headers};
use serde_json::{Map, Value, json};

const HELP: &str = "\
Usage: lembed [OPTIONS] [TEXT...]

Send text (stdin and/or args) to an OpenAI or Gemini embeddings endpoint and write raw JSON to stdout.

Options:
  -K, --flags <FILE>           Load flags from file [env: LLMUTILS_FLAGS]
  -p, --provider <openai|gemini> Provider protocol [default: openai, env: LEMBED_PROVIDER, LLMUTILS_PROVIDER]
  -m, --model <MODEL>          Embedding model ID [env: LEMBED_MODEL, LLMUTILS_MODEL]
      --base-url <URL>         API base URL [env: LLMUTILS_BASE_URL, OPENAI_BASE_URL, GEMINI_BASE_URL]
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
    provider: Option<String>,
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
    let proto_str = args.provider.or_else(|| env_first(&["LEMBED_PROVIDER", "LLMUTILS_PROVIDER"])).unwrap_or_else(|| "openai".to_owned());
    let provider = match proto_str.trim().to_ascii_lowercase().as_str() {
        "openai" => Provider::OpenAi,
        "gemini" => Provider::Gemini,
        other => return Err((EXIT_USAGE, format!("unsupported provider '{other}' (expected 'openai' or 'gemini')"))),
    };
    let model = args.model.or_else(|| env_first(&["LEMBED_MODEL", "LLMUTILS_MODEL"]))
        .ok_or_else(|| (EXIT_USAGE, "missing model: pass -m/--model or set LEMBED_MODEL".to_owned()))?;
    let input = resolve_input(&args.text_parts, args.lines)?;
    let base_url = resolve_base_url(provider, args.base_url.as_deref(), args.allow_insecure_http, env_non_empty).map_err(cfg_err)?;
    let key_file = args.api_key_file.or_else(|| env_non_empty("LLMUTILS_API_KEY_FILE").map(PathBuf::from));
    let api_key = resolve_optional_api_key(provider, args.api_key_env.as_deref(), key_file.as_deref(), env_non_empty).map_err(cfg_err)?;
    let (url, body) = build_embed_request(provider, &base_url, &model, input, args.dimensions, args.encoding_format.as_deref());
    let headers = provider_headers(provider, api_key.as_deref());
    if args.dry_run {
        eprint!("{}", format_dry_run("POST", &url, &headers, Some(&body)));
        return Ok(());
    }
    let timeout = args.timeout.or_else(|| parse_env_num("LLMUTILS_TIMEOUT")).unwrap_or(60);
    let retries = args.retries.or_else(|| parse_env_num("LLMUTILS_RETRIES")).unwrap_or(3);
    let mut stdout = io::stdout().lock();
    HttpClient::new(timeout, retries, args.verbose)
        .post_json_stream(&url, &headers, &body, &mut stdout)
        .map_err(|e| (e.code, e.message))
}

fn build_embed_request(
    provider: Provider,
    base_url: &str,
    model: &str,
    input: Value,
    dimensions: Option<u32>,
    encoding: Option<&str>,
) -> (String, String) {
    if provider == Provider::Gemini {
        return build_gemini_embed(base_url, model, input, dimensions);
    }
    let mut obj = Map::new();
    obj.insert("model".into(), json!(model));
    obj.insert("input".into(), input);
    if let Some(d) = dimensions { obj.insert("dimensions".into(), json!(d)); }
    if let Some(fmt) = encoding { obj.insert("encoding_format".into(), json!(fmt)); }
    (format!("{base_url}/embeddings"), Value::Object(obj).to_string())
}

fn build_gemini_embed(base_url: &str, model: &str, input: Value, dimensions: Option<u32>) -> (String, String) {
    let m = model.strip_prefix("models/").unwrap_or(model);
    let full_model = format!("models/{m}");
    let make_req = |text: Value| {
        let mut r = Map::new();
        r.insert("model".into(), json!(full_model));
        r.insert("content".into(), json!({"parts": [{"text": text}]}));
        if let Some(d) = dimensions { r.insert("outputDimensionality".into(), json!(d)); }
        Value::Object(r)
    };
    if let Value::Array(items) = input {
        let reqs: Vec<Value> = items.into_iter().map(make_req).collect();
        return (format!("{base_url}/models/{m}:batchEmbedContents"), json!({"requests": reqs}).to_string());
    }
    (format!("{base_url}/models/{m}:embedContent"), make_req(input).to_string())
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
        (false, true) => Ok(json!(stdin)),
        (true, false) => Ok(json!(arg_text)),
        (false, false) => Ok(json!(format!("{stdin}\n\n{arg_text}"))),
    }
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
        Short('p') | Long("provider") => args.provider = Some(next_str(parser)?),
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

fn parse_env_num<T: std::str::FromStr>(name: &str) -> Option<T> {
    env_non_empty(name)?.parse::<T>().ok()
}

fn cfg_err(err: ConfigError) -> (u8, String) { (err.code, err.message) }
