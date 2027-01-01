//! What the command line asks for.

/// The default port of the command (SPEC section 12).
pub const DEFAULT_PORT: u16 = 9090;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Run(Options),
    Certificate,
    /// Started by `run` itself, and not listed in the usage.
    RestoreHelper {
        file: String,
    },
    Version,
    Help,
}

/// What `run` takes.
#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub port: u16,
    pub read: Vec<String>,
    pub emulator: bool,
    pub system_proxy: bool,
    /// Implies the system proxy: a simulator has no proxy of its own.
    pub simulator: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            read: Vec::new(),
            emulator: false,
            system_proxy: false,
            simulator: false,
        }
    }
}

/// `None` means bad usage.
pub fn parse(args: &[&str]) -> Option<Command> {
    match args {
        ["--version" | "-V"] => Some(Command::Version),
        ["--help" | "-h"] => Some(Command::Help),
        ["certificate"] => Some(Command::Certificate),
        ["restore-helper", file] => Some(Command::RestoreHelper {
            file: (*file).to_owned(),
        }),
        ["run", options @ ..] => parse_run(options).map(Command::Run),
        _ => None,
    }
}

fn parse_run(mut args: &[&str]) -> Option<Options> {
    let mut options = Options::default();
    loop {
        match args {
            [] => return Some(options),
            ["--emulator", rest @ ..] => {
                options.emulator = true;
                args = rest;
            }
            ["--simulator", rest @ ..] => {
                options.simulator = true;
                options.system_proxy = true;
                args = rest;
            }
            ["--system-proxy", rest @ ..] => {
                options.system_proxy = true;
                args = rest;
            }
            ["--port", value, rest @ ..] => {
                options.port = value.parse().ok()?;
                args = rest;
            }
            ["--read", host, rest @ ..] if !host.starts_with('-') => {
                options.read.push((*host).to_owned());
                args = rest;
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_listens_on_the_default_port_and_changes_nothing() {
        let command = parse(&["run"]);

        assert_eq!(command, Some(Command::Run(Options::default())));
    }

    #[test]
    fn run_takes_its_options_in_any_order() {
        let command = parse(&[
            "run",
            "--read",
            "api.example.com",
            "--port",
            "8000",
            "--system-proxy",
            "--read",
            "*.test",
            "--emulator",
        ]);

        assert_eq!(
            command,
            Some(Command::Run(Options {
                port: 8000,
                read: vec!["api.example.com".to_owned(), "*.test".to_owned()],
                emulator: true,
                system_proxy: true,
                simulator: false,
            }))
        );
    }

    #[test]
    fn a_simulator_needs_the_system_proxy() {
        let Some(Command::Run(options)) = parse(&["run", "--simulator"]) else {
            panic!("not understood");
        };

        assert!(options.simulator && options.system_proxy);
    }

    #[test]
    fn anything_else_is_bad_usage() {
        for args in [
            &[][..],
            &["--verbose"],
            &["run", "--port"],
            &["run", "--port", "http"],
            &["run", "--read", "--port"],
            &["certificate", "extra"],
        ] {
            assert_eq!(parse(args), None, "{args:?}");
        }
    }
}
