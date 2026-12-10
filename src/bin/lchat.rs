use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{
    ConfigError, EXIT_OK, EXIT_USAGE, env_first, env_non_empty, resolve_base_url,
    resolve_optional_api_key,
};
use llmutils::flags::expand_env_args;
use llmutils::http::{HttpClient, format_dry_run, provider_headers};
use llmutils::openresponses::{CompiledRequest, RequestOverrides, compile_request};
use llmutils::request::{ChatProtocol, ChatRequest, build_chat_body};

const HELP: &str = "\
Usage: lchat [OPTIONS] [PROMPT...]

Send a prompt (stdin and/or args) to an LLM provider and write the raw response to stdout.

Options:
  -K, --flags <FILE>           Load flags from file [env: LLMUTILS_FLAGS]
  -p, --provider <PROTOCOL>    openai-chat | openai-responses | anthropic [env: LLMUTILS_PROVIDER]
  -m, --model <MODEL>          Model ID [env: LLMUTILS_MODEL, LCHAT_MODEL]
      --base-url <URL>         API base URL [env: LLMUTILS_BASE_URL, OPENAI_BASE_URL, ANTHROPIC_BASE_URL]
      --api-key-env <VAR>      Env var containing API key
      --api-key-file <PATH>    File containing API key [env: LLMUTILS_API_KEY_FILE]
  -s, --system <TEXT>          System prompt [env: LLMUTILS_SYSTEM, LCHAT_SYSTEM]
      --system-file <PATH>     Read system prompt from file
  -t, --temperature <FLOAT>    Sampling temperature
      --max-tokens <INT>       Max output tokens (default 4096 for anthropic)
      --request                Read Open Responses JSON request from stdin
      --no-stream              Disable SSE streaming (single raw JSON response)
      --timeout <SECS>         Request timeout in seconds [default: 120, env: LLMUTILS_TIMEOUT]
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
    system: Option<String>,
    system_file: Option<PathBuf>,
    temperature: Option<f64>,
    max_tokens: Option<u32>,
    request: bool,
    no_stream: bool,
    timeout: Option<u64>,
    retries: Option<u32>,
    allow_insecure_http: bool,
    dry_run: bool,
    verbose: bool,
    prompt_parts: Vec<String>,
}

enum Action { Help, Version, Run(Box<Args>) }
enum Step { Continue, Done, Early(Action) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lchat: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => { println!("{HELP}"); return Ok(()); }
        Action::Version => { println!("lchat {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
        Action::Run(a) => *a,
    };
    execute(args)
}

fn execute(args: Args) -> Result<(), (u8, String)> {
    let proto_str = args.provider.clone().or_else(|| env_first(&["LLMUTILS_PROVIDER", "LCHAT_PROVIDER"])).unwrap_or_else(|| "openai-chat".to_owned());
    let protocol = ChatProtocol::parse(&proto_str).map_err(cfg_err)?;
    let system = resolve_system(args.system.clone(), args.system_file.as_deref())?;
    let compiled = build_request(&args, protocol, system)?;
    let provider = protocol.provider();
    let base_url = resolve_base_url(provider, args.base_url.as_deref(), args.allow_insecure_http, env_non_empty).map_err(cfg_err)?;
    let key_file = args.api_key_file.or_else(|| env_first(&["LLMUTILS_API_KEY_FILE", "LCHAT_API_KEY_FILE"]).map(PathBuf::from));
    let api_key = resolve_optional_api_key(provider, args.api_key_env.as_deref(), key_file.as_deref(), env_non_empty).map_err(cfg_err)?;
    let url = protocol.endpoint(&base_url);
    let mut headers = provider_headers(provider, api_key.as_deref());
    headers.extend(compiled.extra_headers);
    if args.dry_run {
        eprint!("{}", format_dry_run("POST", &url, &headers, Some(&compiled.body)));
        return Ok(());
    }
    let timeout = args.timeout.or_else(|| parse_env_num(&["LLMUTILS_TIMEOUT", "LCHAT_TIMEOUT"])).unwrap_or(120);
    let retries = args.retries.or_else(|| parse_env_num(&["LLMUTILS_RETRIES", "LCHAT_RETRIES"])).unwrap_or(3);
    let mut stdout = io::stdout().lock();
    HttpClient::new(timeout, retries, args.verbose)
        .post_json_stream(&url, &headers, &compiled.body, &mut stdout)
        .map_err(|e| (e.code, e.message))
}

fn build_request(args: &Args, protocol: ChatProtocol, system: Option<String>) -> Result<CompiledRequest, (u8, String)> {
    let model = args.model.clone().or_else(|| env_first(&["LLMUTILS_MODEL", "LCHAT_MODEL"]));
    if args.request {
        let raw = read_stdin_if_piped()?;
        let ov = RequestOverrides { model, system, temperature: args.temperature, max_tokens: args.max_tokens, stream: !args.no_stream };
        return compile_request(protocol, &raw, &ov).map_err(cfg_err);
    }
    let model = model.ok_or_else(|| (EXIT_USAGE, "missing model: pass -m/--model or set LCHAT_MODEL".to_owned()))?;
    let prompt = resolve_prompt(&args.prompt_parts)?;
    let body = build_chat_body(protocol, &ChatRequest {
        model, prompt, system, temperature: args.temperature, max_tokens: args.max_tokens, stream: !args.no_stream,
    });
    Ok(CompiledRequest { body, extra_headers: Vec::new() })
}

fn resolve_prompt(parts: &[String]) -> Result<String, (u8, String)> {
    let stdin_text = read_stdin_if_piped()?;
    let arg_text = parts.join(" ");
    match (stdin_text.trim().is_empty(), arg_text.trim().is_empty()) {
        (true, true) => Err((EXIT_USAGE, "missing prompt: pass arguments or pipe via stdin".to_owned())),
        (false, true) => Ok(stdin_text),
        (true, false) => Ok(arg_text),
        (false, false) => Ok(format!("{}\n\n{arg_text}", stdin_text.trim_end())),
    }
}

fn read_stdin_if_piped() -> Result<String, (u8, String)> {
    if io::stdin().is_terminal() {
        return Ok(String::new());
    }
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf).map_err(|e| (EXIT_USAGE, format!("failed reading stdin: {e}")))?;
    Ok(buf)
}

fn resolve_system(inline: Option<String>, file: Option<&Path>) -> Result<Option<String>, (u8, String)> {
    if let Some(path) = file {
        let text = fs::read_to_string(path).map_err(|e| (EXIT_USAGE, format!("failed reading '{}': {e}", path.display())))?;
        return Ok(Some(text));
    }
    Ok(inline.or_else(|| env_first(&["LLMUTILS_SYSTEM", "LCHAT_SYSTEM"])))
}

fn parse_args() -> Result<Action, (u8, String)> {
    let expanded = expand_env_args().map_err(cfg_err)?;
    let mut parser = lexopt::Parser::from_iter(expanded);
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
    let Some(arg) = parser.next().map_err(|e| (EXIT_USAGE, e.to_string()))? else {
        return Ok(Step::Done);
    };
    match arg {
        Short('h') | Long("help") => return Ok(Step::Early(Action::Help)),
        Short('V') | Long("version") => return Ok(Step::Early(Action::Version)),
        Short('p') | Long("provider") => args.provider = Some(next_str(parser)?),
        Short('m') | Long("model") => args.model = Some(next_str(parser)?),
        Long("base-url") => args.base_url = Some(next_str(parser)?),
        Long("api-key-env") => args.api_key_env = Some(next_str(parser)?),
        Long("api-key-file") => args.api_key_file = Some(PathBuf::from(next_str(parser)?)),
        Short('s') | Long("system") => args.system = Some(next_str(parser)?),
        Long("system-file") => args.system_file = Some(PathBuf::from(next_str(parser)?)),
        Short('t') | Long("temperature") => args.temperature = Some(next_num(parser, "--temperature")?),
        Long("max-tokens") => args.max_tokens = Some(next_num(parser, "--max-tokens")?),
        Long("request") => args.request = true,
        Long("no-stream") => args.no_stream = true,
        Long("timeout") => args.timeout = Some(next_num(parser, "--timeout")?),
        Long("retries") => args.retries = Some(next_num(parser, "--retries")?),
        Long("allow-insecure-http") => args.allow_insecure_http = true,
        Long("dry-run") => args.dry_run = true,
        Short('v') | Long("verbose") => args.verbose = true,
        Value(val) => args.prompt_parts.push(val.string().map_err(|e| (EXIT_USAGE, e.to_string()))?),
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

fn cfg_err(err: ConfigError) -> (u8, String) {
    (err.code, err.message)
}
