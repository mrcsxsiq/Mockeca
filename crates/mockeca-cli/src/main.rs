mod command;
mod output;
mod report;
mod run;

use std::process::ExitCode;

use command::Command;

const USAGE: &str = "Usage:
  mockeca run [PROJECT] [--scenario NAME] [--unmatched pass|error|drop] [--report FILE]
              [--port PORT] [--read HOST]... [--new-certificate FILE]
              [--emulator] [--simulator] [--system-proxy]
  mockeca certificate
  mockeca --version | --help";

/// Exit codes of SPEC section 12.
const RUN_ERROR: u8 = 1;
const BAD_USAGE: u8 = 2;

/// Why the command did not do what was asked.
enum Failure {
    /// What was asked cannot be.
    Usage(String),
    Run(Box<dyn std::error::Error>),
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let outcome = match command::parse(&args) {
        Some(Command::Version) => {
            println!("mockeca {}", mockeca_core::version());
            return ExitCode::SUCCESS;
        }
        Some(Command::Help) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some(command) => execute(command),
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(BAD_USAGE);
        }
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("mockeca: {message}");
            ExitCode::from(BAD_USAGE)
        }
        Err(Failure::Run(error)) => {
            eprintln!("mockeca: {error}");
            ExitCode::from(RUN_ERROR)
        }
    }
}

fn execute(command: Command) -> Result<(), Failure> {
    match command {
        Command::Run(options) => {
            // The proxy of the computer and the simulators are changed with tools of macOS.
            if options.system_proxy && !cfg!(target_os = "macos") {
                let message = "--simulator and --system-proxy need macOS";
                return Err(Failure::Usage(message.to_owned()));
            }
            run::run(&options)
        }
        Command::Certificate => run::certificate().map_err(Failure::Run),
        Command::RestoreHelper { file } => {
            run::restore_helper(std::path::Path::new(&file));
            Ok(())
        }
        Command::Version | Command::Help => unreachable!("handled before"),
    }
}
