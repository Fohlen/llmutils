use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use lexopt::prelude::*;
use llmutils::config::{
    ConfigError, EXIT_OK, EXIT_RUNTIME, EXIT_USAGE, Provider, env_non_empty, resolve_base_url,
    resolve_optional_api_key,
};
use llmutils::flags::expand_env_args;
use llmutils::http::{HttpClient, format_dry_run, provider_headers_with_version};
use llmutils::models::extract_model_ids;

const HELP: &str = "\
Usage: lmodels [OPTIONS]

List available models from an OpenAI, Anthropic, or Gemini /models endpoint.

Options:
  -K, --flags <FILE>                      Load flags from file [env: LLMUTILS_FLAGS]
  -p, --provider <openai|anthropic|gemini> Provider protocol [env: LLMUTILS_PROVIDER]
      --base-url <URL>                    API base URL [env: LLMUTILS_BASE_URL, OPENAI_BASE_URL, ANTHROPIC_BASE_URL, GEMINI_BASE_URL]
      --api-key-env <VAR>            Env var containing API key
      --api-key-file <PATH>          File containing API key [env: LLMUTILS_API_KEY_FILE]
      --anthropic-version <V>        Anthropic API version header [default: 2023-06-01, env: ANTHROPIC_VERSION]
      --raw                          Print raw /models JSON response untouched
      --timeout <SECS>               Request timeout in seconds [default: 30, env: LLMUTILS_TIMEOUT]
      --retries <N>                  Max retries on transient errors [default: 3, env: LLMUTILS_RETRIES]
      --allow-insecure-http          Allow http:// for non-localhost URLs
      --dry-run                      Print sanitized HTTP request to stderr and exit
  -v, --verbose                      Log retry diagnostics to stderr
  -h, --help                         Print help
  -V, --version                      Print version";

#[derive(Default)]
struct Args {
    provider: Option<String>,
    base_url: Option<String>,
    api_key_env: Option<String>,
    api_key_file: Option<PathBuf>,
    anthropic_version: Option<String>,
    raw: bool,
    timeout: Option<u64>,
    retries: Option<u32>,
    allow_insecure_http: bool,
    dry_run: bool,
    verbose: bool,
}

enum Action { Help, Version, Run(Args) }
enum Step { Continue, Done, Early(Action) }

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err((code, msg)) => {
            if !msg.is_empty() {
                eprintln!("lmodels: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args = match parse_args()? {
        Action::Help => {
            println!("{HELP}");
            return Ok(());
        }
        Action::Version => {
            println!("lmodels {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Action::Run(a) => a,
    };
    execute(args)
}

fn execute(args: Args) -> Result<(), (u8, String)> {
    let provider_str = args.provider.or_else(|| env_non_empty("LLMUTILS_PROVIDER")).unwrap_or_else(|| "openai".to_owned());
    let provider = Provider::parse(&provider_str).map_err(cfg_err)?;
    let base_url = resolve_base_url(provider, args.base_url.as_deref(), args.allow_insecure_http, env_non_empty).map_err(cfg_err)?;
    let key_file = args.api_key_file.or_else(|| env_non_empty("LLMUTILS_API_KEY_FILE").map(PathBuf::from));
    let api_key = resolve_optional_api_key(provider, args.api_key_env.as_deref(), key_file.as_deref(), env_non_empty).map_err(cfg_err)?;
    let url = format!("{base_url}/models");
    let headers = provider_headers_with_version(provider, api_key.as_deref(), args.anthropic_version.as_deref());
    if args.dry_run {
        eprint!("{}", format_dry_run("GET", &url, &headers, None));
        return Ok(());
    }
    let timeout = args.timeout.or_else(|| parse_env_num("LLMUTILS_TIMEOUT")).unwrap_or(30);
    let retries = args.retries.or_else(|| parse_env_num("LLMUTILS_RETRIES")).unwrap_or(3);
    let body = HttpClient::new(timeout, retries, args.verbose)
        .get_text(&url, &headers)
        .map_err(|e| (e.code, e.message))?;
    write_output(&body, args.raw)
}

fn write_output(body: &str, raw: bool) -> Result<(), (u8, String)> {
    let mut out = io::stdout().lock();
    let res = if raw {
        writeln!(out, "{}", body.trim_end())
    } else {
        let ids = extract_model_ids(body)?;
        ids.iter().try_for_each(|id| writeln!(out, "{id}"))
    };
    match res {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err((EXIT_RUNTIME, format!("write failed: {err}"))),
    }
}

fn parse_args() -> Result<Action, (u8, String)> {
    let mut parser = lexopt::Parser::from_iter(expand_env_args().map_err(cfg_err)?);
    let mut args = Args::default();
    loop {
        match parse_next_arg(&mut parser, &mut args)? {
            Step::Continue => {}
            Step::Done => return Ok(Action::Run(args)),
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
        Long("base-url") => args.base_url = Some(next_str(parser)?),
        Long("api-key-env") => args.api_key_env = Some(next_str(parser)?),
        Long("api-key-file") => args.api_key_file = Some(PathBuf::from(next_str(parser)?)),
        Long("anthropic-version") => args.anthropic_version = Some(next_str(parser)?),
        Long("raw") => args.raw = true,
        Long("timeout") => args.timeout = Some(next_num(parser, "--timeout")?),
        Long("retries") => args.retries = Some(next_num(parser, "--retries")?),
        Long("allow-insecure-http") => args.allow_insecure_http = true,
        Long("dry-run") => args.dry_run = true,
        Short('v') | Long("verbose") => args.verbose = true,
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

fn cfg_err(err: ConfigError) -> (u8, String) {
    (err.code, err.message)
}
