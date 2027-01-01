mod command;
#[cfg(target_os = "macos")]
mod emulators;
#[cfg(target_os = "macos")]
mod output;
#[cfg(target_os = "macos")]
mod run;
#[cfg(target_os = "macos")]
mod simulators;

use std::process::ExitCode;

use command::Command;

const USAGE: &str = "Usage:
  mockeca run [--port PORT] [--read HOST]... [--emulator] [--simulator] [--system-proxy]
  mockeca certificate
  mockeca --version | --help";

/// Exit codes of SPEC section 12.
const RUN_ERROR: u8 = 1;
const BAD_USAGE: u8 = 2;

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
        Err(error) => {
            eprintln!("mockeca: {error}");
            ExitCode::from(RUN_ERROR)
        }
    }
}

#[cfg(target_os = "macos")]
fn execute(command: Command) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Command::Run(options) => run::run(&options),
        Command::Certificate => run::certificate(),
        Command::RestoreHelper { file } => {
            run::restore_helper(std::path::Path::new(&file));
            Ok(())
        }
        Command::Version | Command::Help => unreachable!("handled before"),
    }
}

/// The certificate authority lives in the Keychain.
#[cfg(not(target_os = "macos"))]
fn execute(command: Command) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Command::Run(options) => Err(format!("running needs macOS ({options:?})").into()),
        Command::RestoreHelper { file } => Err(format!("restoring {file} needs macOS").into()),
        _ => Err("this needs macOS".into()),
    }
}
