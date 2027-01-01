//! Connects the devices of this Mac to a running proxy, and gives them back as they were.
//!
//! The app and the command line both go through here.

use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    android::{self, Adb, AndroidError},
    simulator::{self, Simctl, SimulatorError},
    system_proxy::{MacNetwork, Plan, SystemProxyError},
    undo::{Changes, UndoError},
};

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    #[error("adb not found: install the Android SDK platform tools")]
    NoAdb,
    #[error("no Android emulator is running")]
    NoEmulator,
    #[error("no iOS simulator is booted")]
    NoSimulator,
    #[error("could not write the certificate: {0}")]
    File(#[from] io::Error),
    #[error(transparent)]
    Android(#[from] AndroidError),
    #[error(transparent)]
    Simulator(#[from] SimulatorError),
    #[error(transparent)]
    SystemProxy(#[from] SystemProxyError),
    #[error(transparent)]
    Undo(#[from] UndoError),
}

/// The file that keeps what takes the changes back, shared by the app and the command line.
pub fn undo_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let folder = if cfg!(target_os = "macos") {
        "Library/Application Support/Mockeca"
    } else {
        ".local/state/mockeca"
    };
    Some(PathBuf::from(home).join(folder).join("undo.json"))
}

/// What this process changed on the devices of this Mac, to connect them to the proxy.
pub struct Devices {
    undo_file: PathBuf,
    /// Builds the command of the helper process, which must call [`crate::undo::watch`].
    helper: Box<dyn Fn(&Path) -> Command + Send>,
    port: u16,
    certificate_pem: String,
    changes: Option<Changes>,
    system_proxy: Option<String>,
    failures: Vec<String>,
}

impl Devices {
    /// `port` is where the proxy listens and `certificate_pem` what devices must trust.
    pub fn new(
        undo_file: PathBuf,
        helper: impl Fn(&Path) -> Command + Send + 'static,
        port: u16,
        certificate_pem: String,
    ) -> Self {
        Self {
            undo_file,
            helper: Box::new(helper),
            port,
            certificate_pem,
            changes: None,
            system_proxy: None,
            failures: Vec::new(),
        }
    }

    /// Takes back what an earlier run left behind. Call it when starting.
    pub fn recover(&mut self) -> Result<(), DeviceError> {
        if self.undo_file.exists() {
            self.changes()?;
        }
        Ok(())
    }

    /// Points every running emulator at the proxy, leaves the certificate in its Downloads
    /// folder and returns their serial numbers.
    pub fn connect_emulators(&mut self) -> Result<Vec<String>, DeviceError> {
        let adb = Adb::find().ok_or(DeviceError::NoAdb)?;
        let serials = android::running_emulators(&adb)?;
        if serials.is_empty() {
            return Err(DeviceError::NoEmulator);
        }

        let port = self.port;
        self.with_certificate_file("crt", |devices, certificate| {
            for serial in &serials {
                android::send_certificate(&adb, serial, certificate)?;
                let connection = android::Connection::plan(&adb, serial, port)?;
                devices
                    .changes()?
                    .will_change([connection.undo(adb.path())])?;
                connection.apply(&adb)?;
            }
            Ok(())
        })?;
        Ok(serials)
    }

    /// Makes every booted simulator trust the certificate, turns on the system proxy, which
    /// they use, and returns their names.
    pub fn connect_simulators(&mut self) -> Result<Vec<String>, DeviceError> {
        let booted = simulator::booted(&Simctl)?;
        if booted.is_empty() {
            return Err(DeviceError::NoSimulator);
        }

        // Before the proxy: a simulator that does not trust the certificate yet would fail.
        self.with_certificate_file("pem", |_, certificate| {
            for device in &booted {
                simulator::trust_certificate(&Simctl, device, certificate)?;
            }
            Ok(())
        })?;
        self.use_system_proxy()?;
        Ok(booted.into_iter().map(|device| device.name).collect())
    }

    /// Points this Mac at the proxy and returns the network service changed.
    pub fn use_system_proxy(&mut self) -> Result<String, DeviceError> {
        if let Some(service) = &self.system_proxy {
            return Ok(service.clone());
        }
        let plan = Plan::for_port(&MacNetwork, self.port)?;
        self.changes()?.will_change(plan.undo.clone())?;
        plan.apply(&MacNetwork)?;
        self.system_proxy = Some(plan.service.clone());
        Ok(plan.service)
    }

    /// Takes every change back. Returns the commands that failed, for the user to run.
    pub fn disconnect(&mut self) -> Vec<String> {
        let mut failures = std::mem::take(&mut self.failures);
        if let Some(changes) = self.changes.take() {
            failures.extend(changes.undo());
        }
        self.system_proxy = None;
        failures
    }

    /// The changes of this process, starting the helper the first time.
    fn changes(&mut self) -> Result<&mut Changes, DeviceError> {
        if self.changes.is_none() {
            let helper = (self.helper)(&self.undo_file);
            let (changes, failures) = Changes::start(&self.undo_file, helper)?;
            self.failures.extend(failures);
            self.changes = Some(changes);
        }
        Ok(self.changes.as_mut().expect("set above"))
    }

    /// `adb` and `simctl` read the certificate, which is public, from a file.
    fn with_certificate_file(
        &mut self,
        extension: &str,
        work: impl FnOnce(&mut Self, &Path) -> Result<(), DeviceError>,
    ) -> Result<(), DeviceError> {
        let file =
            std::env::temp_dir().join(format!("mockeca-ca-{}.{extension}", std::process::id()));
        std::fs::write(&file, &self.certificate_pem)?;
        let result = work(self, &file);
        std::fs::remove_file(&file)?;
        result
    }
}
