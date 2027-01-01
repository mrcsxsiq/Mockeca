//! What the command line asks for.

/// The default port of the command (SPEC section 12).
pub const DEFAULT_PORT: u16 = 9090;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Run {
        port: u16,
        read: Vec<String>,
        emulator: bool,
    },
    Certificate,
    Version,
    Help,
}

/// `None` means bad usage.
pub fn parse(args: &[&str]) -> Option<Command> {
    match args {
        ["--version" | "-V"] => Some(Command::Version),
        ["--help" | "-h"] => Some(Command::Help),
        ["certificate"] => Some(Command::Certificate),
        ["run", options @ ..] => parse_run(options),
        _ => None,
    }
}

fn parse_run(mut options: &[&str]) -> Option<Command> {
    let mut port = DEFAULT_PORT;
    let mut read = Vec::new();
    let mut emulator = false;
    loop {
        match options {
            [] => {
                return Some(Command::Run {
                    port,
                    read,
                    emulator,
                });
            }
            ["--emulator", rest @ ..] => {
                emulator = true;
                options = rest;
            }
            ["--port", value, rest @ ..] => {
                port = value.parse().ok()?;
                options = rest;
            }
            ["--read", host, rest @ ..] if !host.starts_with('-') => {
                read.push((*host).to_owned());
                options = rest;
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_listens_on_the_default_port_and_reads_nothing() {
        let command = parse(&["run"]);

        assert_eq!(
            command,
            Some(Command::Run {
                port: DEFAULT_PORT,
                read: vec![],
                emulator: false
            })
        );
    }

    #[test]
    fn run_takes_a_port_and_the_hosts_to_read() {
        let command = parse(&[
            "run",
            "--read",
            "api.example.com",
            "--port",
            "8000",
            "--read",
            "*.test",
            "--emulator",
        ]);

        assert_eq!(
            command,
            Some(Command::Run {
                port: 8000,
                read: vec!["api.example.com".to_owned(), "*.test".to_owned()],
                emulator: true
            })
        );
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
