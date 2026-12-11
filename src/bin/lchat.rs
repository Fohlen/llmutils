use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{
    ConfigError, EXIT_OK, EXIT_USAGE, env_non_empty, read_stdin_if_piped, resolve_base_url,
    resolve_optional_api_key,
};
use llmutils::flags::expand_env_args;
use llmutils::http::{HttpClient, format_dry_run, provider_headers_with_version};
use llmutils::providers::{
    ChatProtocol, ChatRequest, CompiledRequest, ReasoningEffort, RequestOverrides, build_chat_body,
    compile_request,
};

const HELP: &str = "\
Usage: lchat [OPTIONS] [PROMPT...]

Send a prompt (stdin and/or args) to an LLM provider and write the raw response to stdout.

Options:
  -K, --flags <FILE>           Load flags from file [env: LLMUTILS_FLAGS]
  -p, --provider <PROTOCOL>    openai-chat | openai-responses | anthropic | gemini [env: LLMUTILS_PROVIDER]
  -m, --model <MODEL>          Model ID [env: LLMUTILS_MODEL]
      --base-url <URL>         API base URL [env: LLMUTILS_BASE_URL, OPENAI_BASE_URL, ANTHROPIC_BASE_URL, GEMINI_BASE_URL]
      --api-key-env <VAR>      Env var containing API key
      --api-key-file <PATH>    File containing API key [env: LLMUTILS_API_KEY_FILE]
      --anthropic-version <V>  Anthropic API version header [default: 2023-06-01, env: ANTHROPIC_VERSION]
  -s, --system <TEXT>          System prompt [env: LLMUTILS_SYSTEM]
      --system-file <PATH>     Read system prompt from file
  -t, --temperature <FLOAT>    Sampling temperature
      --max-tokens <INT>       Max output tokens (default 4096 for anthropic)
      --reasoning-effort <LVL> Reasoning effort: low | medium | high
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
    anthropic_version: Option<String>,
    system: Option<String>,
    system_file: Option<PathBuf>,
    temperature: Option<f64>,
    max_tokens: Option<u32>,
    reasoning_effort: Option<ReasoningEffort>,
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
    let proto_str = args.provider.clone().or_else(|| env_non_empty("LLMUTILS_PROVIDER")).unwrap_or_else(|| "openai-chat".to_owned());
    let protocol = ChatProtocol::parse(&proto_str).map_err(cfg_err)?;
    let system = resolve_system(args.system.clone(), args.system_file.as_deref())?;
    let (compiled, model) = build_request(&args, protocol, system)?;
    let provider = protocol.provider();
    let base_url = resolve_base_url(provider, args.base_url.as_deref(), args.allow_insecure_http, env_non_empty).map_err(cfg_err)?;
    let key_file = args.api_key_file.or_else(|| env_non_empty("LLMUTILS_API_KEY_FILE").map(PathBuf::from));
    let api_key = resolve_optional_api_key(provider, args.api_key_env.as_deref(), key_file.as_deref(), env_non_empty).map_err(cfg_err)?;
    let url = protocol.endpoint_for(&base_url, &model, !args.no_stream);
    let mut headers = provider_headers_with_version(provider, api_key.as_deref(), args.anthropic_version.as_deref());
    headers.extend(compiled.extra_headers);
    if args.dry_run {
        eprint!("{}", format_dry_run("POST", &url, &headers, Some(&compiled.body)));
        return Ok(());
    }
    let timeout = args.timeout.or_else(|| parse_env_num("LLMUTILS_TIMEOUT")).unwrap_or(120);
    let retries = args.retries.or_else(|| parse_env_num("LLMUTILS_RETRIES")).unwrap_or(3);
    let mut stdout = io::stdout().lock();
    HttpClient::new(timeout, retries, args.verbose)
        .post_json_stream(&url, &headers, &compiled.body, &mut stdout)
        .map_err(|e| (e.code, e.message))
}

fn build_request(args: &Args, protocol: ChatProtocol, system: Option<String>) -> Result<(CompiledRequest, String), (u8, String)> {
    let model = args.model.clone().or_else(|| env_non_empty("LLMUTILS_MODEL"));
    if args.request {
        let raw = read_stdin_if_piped()?;
        let ov = RequestOverrides {
            model: model.clone(),
            system,
            temperature: args.temperature,
            max_tokens: args.max_tokens,
            reasoning_effort: args.reasoning_effort,
            stream: !args.no_stream,
        };
        let resolved_model = model.or_else(|| {
            serde_json::from_str::<serde_json::Value>(&raw).ok()?.get("model")?.as_str().map(str::to_owned)
        }).unwrap_or_default();
        return compile_request(protocol, &raw, &ov).map(|c| (c, resolved_model)).map_err(cfg_err);
    }
    let model = model.ok_or_else(|| (EXIT_USAGE, "missing model: pass -m/--model or set LLMUTILS_MODEL".to_owned()))?;
    let prompt = resolve_prompt(&args.prompt_parts)?;
    let body = build_chat_body(protocol, &ChatRequest {
        model: model.clone(),
        prompt,
        system,
        temperature: args.temperature,
        max_tokens: args.max_tokens,
        reasoning_effort: args.reasoning_effort,
        stream: !args.no_stream,
    });
    Ok((CompiledRequest { body, extra_headers: Vec::new() }, model))
}

fn resolve_prompt(parts: &[String]) -> Result<String, (u8, String)> {
    let stdin_text = read_stdin_if_piped()?;
    let arg_text = parts.join(" ");
    match (stdin_text.trim().is_empty(), arg_text.trim().is_empty()) {
        (true, true) => Err((EXIT_USAGE, "missing prompt: pass arguments or pipe via stdin".to_owned())),
        (false, true) => Ok(stdin_text),
        (true, false) => Ok(arg_text),
        (false, false) => Ok(format!("{stdin_text}\n\n{arg_text}")),
    }
}

fn resolve_system(inline: Option<String>, file: Option<&Path>) -> Result<Option<String>, (u8, String)> {
    if let Some(path) = file {
        let text = fs::read_to_string(path).map_err(|e| (EXIT_USAGE, format!("failed reading '{}': {e}", path.display())))?;
        return Ok(Some(text));
    }
    Ok(inline.or_else(|| env_non_empty("LLMUTILS_SYSTEM")))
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
        Short('p') => args.provider = Some(next_str(parser)?),
        Short('m') => args.model = Some(next_str(parser)?),
        Short('s') => args.system = Some(next_str(parser)?),
        Short('t') => args.temperature = Some(next_num(parser, "--temperature")?),
        Short('v') => args.verbose = true,
        Long(name) => {
            let owned = name.to_owned();
            parse_long_arg(&owned, parser, args)?;
        }
        Value(val) => args.prompt_parts.push(val.string().map_err(|e| (EXIT_USAGE, e.to_string()))?),
        _ => return Err((EXIT_USAGE, arg.unexpected().to_string())),
    }
    Ok(Step::Continue)
}

fn parse_long_arg(name: &str, parser: &mut lexopt::Parser, args: &mut Args) -> Result<(), (u8, String)> {
    match name {
        "provider" => args.provider = Some(next_str(parser)?),
        "model" => args.model = Some(next_str(parser)?),
        "base-url" => args.base_url = Some(next_str(parser)?),
        "api-key-env" => args.api_key_env = Some(next_str(parser)?),
        "api-key-file" => args.api_key_file = Some(PathBuf::from(next_str(parser)?)),
        "anthropic-version" => args.anthropic_version = Some(next_str(parser)?),
        "system" => args.system = Some(next_str(parser)?),
        "system-file" => args.system_file = Some(PathBuf::from(next_str(parser)?)),
        "temperature" => args.temperature = Some(next_num(parser, "--temperature")?),
        "max-tokens" => args.max_tokens = Some(next_num(parser, "--max-tokens")?),
        "reasoning-effort" => args.reasoning_effort = Some(ReasoningEffort::parse(&next_str(parser)?).map_err(cfg_err)?),
        "request" => args.request = true,
        "no-stream" => args.no_stream = true,
        "timeout" => args.timeout = Some(next_num(parser, "--timeout")?),
        "retries" => args.retries = Some(next_num(parser, "--retries")?),
        "allow-insecure-http" => args.allow_insecure_http = true,
        "dry-run" => args.dry_run = true,
        "verbose" => args.verbose = true,
        other => return Err((EXIT_USAGE, format!("invalid option '--{other}'"))),
    }
    Ok(())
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

fn cfg_err(err: ConfigError) -> (u8, String) {
    (err.code, err.message)
}
