//! What the command line asks for.

use mockeca_core::project::Unmatched;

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
    /// The folder of the project.
    pub project: Option<String>,
    /// These three are about the project, and need one.
    pub scenario: Option<String>,
    pub unmatched: Option<Unmatched>,
    pub report: Option<String>,
    pub port: u16,
    pub read: Vec<String>,
    /// Where to write the certificate made for this run only.
    pub new_certificate: Option<String>,
    pub emulator: bool,
    pub system_proxy: bool,
    /// Implies the system proxy: a simulator has no proxy of its own.
    pub simulator: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            project: None,
            scenario: None,
            unmatched: None,
            report: None,
            port: DEFAULT_PORT,
            read: Vec::new(),
            new_certificate: None,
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
            [] => break,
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
            // A value never starts with a dash: that is the next option.
            [name, value, rest @ ..] if name.starts_with("--") && !value.starts_with('-') => {
                let value = (*value).to_owned();
                match *name {
                    "--read" => options.read.push(value),
                    "--scenario" => options.scenario = Some(value),
                    "--report" => options.report = Some(value),
                    "--new-certificate" => options.new_certificate = Some(value),
                    "--unmatched" => options.unmatched = Some(policy(&value)?),
                    _ => return None,
                }
                args = rest;
            }
            [project, rest @ ..] if !project.starts_with('-') && options.project.is_none() => {
                options.project = Some((*project).to_owned());
                args = rest;
            }
            _ => return None,
        }
    }
    let about_a_project =
        options.scenario.is_some() || options.unmatched.is_some() || options.report.is_some();
    (options.project.is_some() || !about_a_project).then_some(options)
}

/// "Stop at breakpoint" is not one: without a window nobody can answer it.
fn policy(name: &str) -> Option<Unmatched> {
    match name {
        "pass" => Some(Unmatched::Pass),
        "error" => Some(Unmatched::Error { status: 501 }),
        "drop" => Some(Unmatched::Drop),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(args: &[&str]) -> Options {
        let Some(Command::Run(options)) = parse(args) else {
            panic!("not understood: {args:?}");
        };
        options
    }

    #[test]
    fn run_listens_on_the_default_port_and_changes_nothing() {
        assert_eq!(options(&["run"]), Options::default());
    }

    #[test]
    fn run_takes_its_options_in_any_order() {
        let parsed = options(&[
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
            parsed,
            Options {
                port: 8000,
                read: vec!["api.example.com".to_owned(), "*.test".to_owned()],
                emulator: true,
                system_proxy: true,
                ..Options::default()
            }
        );
    }

    #[test]
    fn run_takes_a_project_and_what_is_about_it() {
        let parsed = options(&[
            "run",
            "--scenario",
            "Everything down",
            "Shop.mockeca",
            "--unmatched",
            "error",
            "--report",
            "report.json",
            "--new-certificate",
            "ca.pem",
        ]);

        assert_eq!(
            parsed,
            Options {
                project: Some("Shop.mockeca".to_owned()),
                scenario: Some("Everything down".to_owned()),
                unmatched: Some(Unmatched::Error { status: 501 }),
                report: Some("report.json".to_owned()),
                new_certificate: Some("ca.pem".to_owned()),
                ..Options::default()
            }
        );
    }

    #[test]
    fn a_simulator_needs_the_system_proxy() {
        let parsed = options(&["run", "--simulator"]);

        assert!(parsed.simulator && parsed.system_proxy);
    }

    #[test]
    fn anything_else_is_bad_usage() {
        for args in [
            &[][..],
            &["--verbose"],
            &["run", "--port"],
            &["run", "--port", "http"],
            &["run", "--read", "--port"],
            &["run", "--scenario", "Down"],
            &["run", "--report", "report.json"],
            &["run", "Shop.mockeca", "--unmatched", "breakpoint"],
            &["run", "Shop.mockeca", "Other.mockeca"],
            &["run", "--color", "always"],
            &["certificate", "extra"],
        ] {
            assert_eq!(parse(args), None, "{args:?}");
        }
    }
}
