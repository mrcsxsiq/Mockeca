use std::process::ExitCode;

const USAGE: &str = "Usage: mockeca --version | --help";

/// Exit code for bad usage (SPEC section 12).
const BAD_USAGE: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version" | "-V"] => println!("mockeca {}", mockeca_core::version()),
        ["--help" | "-h"] => println!("{USAGE}"),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(BAD_USAGE);
        }
    }

    ExitCode::SUCCESS
}
