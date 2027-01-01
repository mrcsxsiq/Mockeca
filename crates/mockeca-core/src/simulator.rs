//! The iOS simulator (SPEC section 13). It uses the network of the Mac, so the system proxy has
//! to be on; only the certificate is set on the simulator itself.

use std::{io, path::Path, process::Command};

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum SimulatorError {
    #[error("could not run simctl: {0}")]
    Run(#[from] io::Error),
    #[error("simctl failed: {0}")]
    Failed(String),
    #[error("could not read what simctl printed: {0}")]
    Unreadable(#[from] serde_json::Error),
}

/// Runs an `xcrun simctl` command and returns what it printed.
pub trait RunSimctl {
    fn run(&self, args: &[&str]) -> Result<String, SimulatorError>;
}

/// The `simctl` of the selected Xcode.
pub struct Simctl;

impl RunSimctl for Simctl {
    fn run(&self, args: &[&str]) -> Result<String, SimulatorError> {
        let output = Command::new("/usr/bin/xcrun")
            .arg("simctl")
            .args(args)
            .output()?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(SimulatorError::Failed(message));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Simulator {
    pub udid: String,
    pub name: String,
}

/// The iPhone and iPad simulators that are booted.
pub fn booted(simctl: &impl RunSimctl) -> Result<Vec<Simulator>, SimulatorError> {
    #[derive(Deserialize)]
    struct List {
        /// By runtime, such as `com.apple.CoreSimulator.SimRuntime.iOS-27-3`.
        devices: std::collections::BTreeMap<String, Vec<Simulator>>,
    }

    let list: List = serde_json::from_str(&simctl.run(&["list", "devices", "booted", "--json"])?)?;
    Ok(list
        .devices
        .into_iter()
        .filter(|(runtime, _)| runtime.contains(".iOS-"))
        .flat_map(|(_, devices)| devices)
        .collect())
}

/// Makes the simulator trust the certificate in `file`.
pub fn trust_certificate(
    simctl: &impl RunSimctl,
    simulator: &Simulator,
    file: &Path,
) -> Result<(), SimulatorError> {
    let file = file.to_string_lossy();
    simctl.run(&["keychain", &simulator.udid, "add-root-cert", &file])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    struct Fake {
        answer: &'static str,
        commands: RefCell<Vec<String>>,
    }

    impl RunSimctl for Fake {
        fn run(&self, args: &[&str]) -> Result<String, SimulatorError> {
            self.commands.borrow_mut().push(args.join(" "));
            Ok(self.answer.to_owned())
        }
    }

    #[test]
    fn booted_phones_and_tablets_trust_the_certificate() {
        let simctl = Fake {
            answer: r#"{"devices":{
                "com.apple.CoreSimulator.SimRuntime.iOS-27-3":[
                    {"udid":"A","name":"iPhone","state":"Booted"}],
                "com.apple.CoreSimulator.SimRuntime.watchOS-27-0":[
                    {"udid":"B","name":"Watch","state":"Booted"}],
                "com.apple.CoreSimulator.SimRuntime.iOS-27-2":[]
            }}"#,
            commands: RefCell::default(),
        };

        let simulators = booted(&simctl).unwrap();
        trust_certificate(&simctl, &simulators[0], Path::new("/tmp/ca.pem")).unwrap();

        assert_eq!(simulators.len(), 1);
        assert_eq!(
            simctl.commands.borrow().last().unwrap(),
            "keychain A add-root-cert /tmp/ca.pem"
        );
    }
}
