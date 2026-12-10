use std::process::ExitCode;

fn main() -> ExitCode {
    let mut parser = lexopt::Parser::from_env();
    if let Ok(Some(arg)) = parser.next() {
        return match arg {
            lexopt::Arg::Short('h') | lexopt::Arg::Long("help") => {
                println!("Usage: lmodels [OPTIONS]");
                ExitCode::SUCCESS
            }
            lexopt::Arg::Short('V') | lexopt::Arg::Long("version") => {
                println!("lmodels {}", env!("CARGO_PKG_VERSION"));
                ExitCode::SUCCESS
            }
            _ => {
                eprintln!("lmodels: unexpected argument: {}", arg.unexpected());
                ExitCode::from(2)
            }
        };
    }
    ExitCode::SUCCESS
}
