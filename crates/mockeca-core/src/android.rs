//! Android emulators (SPEC section 13). It is the emulator that is pointed at the proxy, never
//! the Mac, and it is always given back the setting it had.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crate::undo::UndoCommand;

/// The address of the Mac, seen from an emulator.
const MAC: &str = "10.0.2.2";
/// The value of `http_proxy` that means no proxy.
const NO_PROXY: &str = ":0";
/// Where the certificate is left for the user to install.
const CERTIFICATE: &str = "/sdcard/Download/mockeca-ca.crt";

#[derive(Debug, thiserror::Error)]
pub enum AndroidError {
    #[error("could not run adb: {0}")]
    Run(#[from] std::io::Error),
    #[error("adb failed: {0}")]
    Failed(String),
}

/// Runs an `adb` command and returns what it printed.
pub trait RunAdb {
    fn run(&self, args: &[&str]) -> Result<String, AndroidError>;
}

/// The `adb` of the Android SDK.
pub struct Adb {
    path: PathBuf,
}

impl Adb {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Looks where `ANDROID_HOME` or `ANDROID_SDK_ROOT` point, then in the folder where the SDK
    /// is installed by default, on a Mac and on Linux, then in `PATH`.
    pub fn find() -> Option<Self> {
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        let sdks = [
            variable("ANDROID_HOME"),
            variable("ANDROID_SDK_ROOT"),
            variable("HOME").map(|home| home.join("Library/Android/sdk")),
            variable("HOME").map(|home| home.join("Android/Sdk")),
        ];
        let paths = std::env::var_os("PATH").unwrap_or_default();

        sdks.into_iter()
            .flatten()
            .map(|sdk| sdk.join("platform-tools/adb"))
            .chain(std::env::split_paths(&paths).map(|folder| folder.join("adb")))
            .find(|path| path.is_file())
            .map(|path| Self { path })
    }
}

impl RunAdb for Adb {
    fn run(&self, args: &[&str]) -> Result<String, AndroidError> {
        let output = Command::new(&self.path).args(args).output()?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(AndroidError::Failed(message));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// The emulators that are running and ready. Physical devices are left out.
pub fn running_emulators(adb: &impl RunAdb) -> Result<Vec<String>, AndroidError> {
    Ok(adb
        .run(&["devices"])?
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(serial, state)| serial.starts_with("emulator-") && state.trim() == "device")
        .map(|(serial, _)| serial.to_owned())
        .collect())
}

/// What the emulator was named when it was created, or its serial number when it does not say.
pub fn name(adb: &impl RunAdb, serial: &str) -> String {
    let said = adb.run(&["-s", serial, "emu", "avd", "name"]);
    // The name on a line, then `OK`.
    let first = said.ok().and_then(|said| {
        let line = said.lines().next()?.trim();
        (!line.is_empty() && line != "OK").then(|| line.replace('_', " "))
    });
    first.unwrap_or_else(|| serial.to_owned())
}

/// Leaves the certificate in the Downloads folder of the emulator.
pub fn send_certificate(
    adb: &impl RunAdb,
    serial: &str,
    certificate: &Path,
) -> Result<(), AndroidError> {
    let certificate = certificate.to_string_lossy();
    adb.run(&["-s", serial, "push", &certificate, CERTIFICATE])?;
    Ok(())
}

/// What has to change for an emulator to use the proxy, and the setting to give back.
#[derive(Debug)]
pub struct Connection {
    serial: String,
    ours: String,
    previous: String,
}

impl Connection {
    /// Reads the setting of the emulator, to point it at the proxy that listens on `port` of
    /// this Mac. Nothing is changed.
    pub fn plan(adb: &impl RunAdb, serial: &str, port: u16) -> Result<Self, AndroidError> {
        let ours = format!("{MAC}:{port}");
        let found = adb.run(&[
            "-s",
            serial,
            "shell",
            "settings",
            "get",
            "global",
            "http_proxy",
        ])?;
        let found = found.trim();
        // Ours already there was left by a run that did not end well. The value goes back through
        // the shell of the device, so anything that does not look like an address is dropped.
        let keep = found != ours
            && found != "null"
            && !found.is_empty()
            && found
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c));
        let previous = if keep { found } else { NO_PROXY }.to_owned();

        Ok(Self {
            serial: serial.to_owned(),
            ours,
            previous,
        })
    }

    pub fn serial(&self) -> &str {
        &self.serial
    }

    /// Points the emulator at the proxy. Keep [`Connection::undo`] before calling it.
    pub fn apply(&self, adb: &impl RunAdb) -> Result<(), AndroidError> {
        set_proxy(adb, &self.serial, &self.ours)
    }

    /// The command that gives the emulator back the setting it had.
    pub fn undo(&self, adb: &Path) -> UndoCommand {
        let args = set_proxy_args(&self.serial, &self.previous);
        UndoCommand {
            program: adb.display().to_string(),
            args: args.into_iter().map(str::to_owned).collect(),
        }
    }
}

fn set_proxy(adb: &impl RunAdb, serial: &str, value: &str) -> Result<(), AndroidError> {
    adb.run(&set_proxy_args(serial, value))?;
    Ok(())
}

fn set_proxy_args<'a>(serial: &'a str, value: &'a str) -> [&'a str; 8] {
    [
        "-s",
        serial,
        "shell",
        "settings",
        "put",
        "global",
        "http_proxy",
        value,
    ]
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Answers every command with `answer` and remembers them.
    struct Fake {
        answer: &'static str,
        commands: RefCell<Vec<String>>,
    }

    impl Fake {
        fn answering(answer: &'static str) -> Self {
            Self {
                answer,
                commands: RefCell::default(),
            }
        }

        fn last(&self) -> String {
            self.commands.borrow().last().unwrap().clone()
        }
    }

    impl RunAdb for Fake {
        fn run(&self, args: &[&str]) -> Result<String, AndroidError> {
            self.commands.borrow_mut().push(args.join(" "));
            Ok(self.answer.to_owned())
        }
    }

    #[test]
    fn an_emulator_is_known_by_the_name_it_was_created_with() {
        let named = Fake::answering("Pixel_8_API_35\nOK\n");
        assert_eq!(name(&named, "emulator-5554"), "Pixel 8 API 35");

        let silent = Fake::answering("OK\n");
        assert_eq!(name(&silent, "emulator-5554"), "emulator-5554");
    }

    #[test]
    fn only_emulators_that_are_ready_are_listed() {
        let adb = Fake::answering(
            "List of devices attached\nemulator-5554\tdevice\nemulator-5556\toffline\n\
             R58M123\tdevice\nemulator-5580\tdevice\n\n",
        );

        assert_eq!(
            running_emulators(&adb).unwrap(),
            ["emulator-5554", "emulator-5580"]
        );
    }

    fn undo(connection: &Connection) -> String {
        connection.undo(Path::new("adb")).args.join(" ")
    }

    #[test]
    fn the_emulator_is_pointed_at_the_mac_and_given_back() {
        let adb = Fake::answering("proxy.example:8080\n");

        let connection = Connection::plan(&adb, "emulator-5554", 9090).unwrap();
        assert!(
            adb.last().ends_with("get global http_proxy"),
            "planning changes nothing"
        );
        connection.apply(&adb).unwrap();

        assert_eq!(
            adb.last(),
            "-s emulator-5554 shell settings put global http_proxy 10.0.2.2:9090"
        );
        assert_eq!(
            undo(&connection),
            "-s emulator-5554 shell settings put global http_proxy proxy.example:8080"
        );
    }

    #[test]
    fn an_emulator_is_never_left_pointing_at_a_proxy_that_was_not_there() {
        for found in ["null\n", "", ":0\n", "10.0.2.2:9090\n", "a;reboot\n"] {
            let adb = Fake::answering(found);

            let connection = Connection::plan(&adb, "emulator-5554", 9090).unwrap();

            assert!(undo(&connection).ends_with("http_proxy :0"), "{found:?}");
        }
    }
}
