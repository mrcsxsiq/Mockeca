//! `--emulator`: the running Android emulators, for as long as the proxy runs.

use std::error::Error;

use mockeca_core::android::{self, Adb, Connection};

/// Gives the emulators back their own setting when dropped.
pub struct Emulators {
    adb: Adb,
    connections: Vec<Connection>,
}

impl Emulators {
    /// Points every running emulator at the proxy on `port` and leaves the certificate there.
    pub fn connect(port: u16, certificate_pem: &str) -> Result<Self, Box<dyn Error>> {
        let adb = Adb::find().ok_or("adb not found: install the Android SDK platform tools")?;
        let serials = android::running_emulators(&adb)?;
        if serials.is_empty() {
            return Err("no Android emulator is running".into());
        }

        // The certificate is public. It goes through a file because `adb` sends files.
        let file = std::env::temp_dir().join(format!("mockeca-ca-{}.crt", std::process::id()));
        std::fs::write(&file, certificate_pem)?;

        let mut emulators = Self {
            adb,
            connections: Vec::new(),
        };
        let connected = serials.iter().try_for_each(|serial| {
            android::send_certificate(&emulators.adb, serial, &file)?;
            let connection = Connection::open(&emulators.adb, serial, port)?;
            emulators.connections.push(connection);
            eprintln!("{serial}: using the proxy.");
            Ok::<_, android::AndroidError>(())
        });
        std::fs::remove_file(&file)?;
        connected?;

        eprintln!(
            "To read HTTPS, install the certificate once on the emulator: search for \
             \"CA certificate\" in Settings and pick mockeca-ca.crt in Downloads."
        );
        Ok(emulators)
    }
}

impl Drop for Emulators {
    fn drop(&mut self) {
        for connection in &self.connections {
            let serial = connection.serial();
            match connection.close(&self.adb) {
                Ok(()) => eprintln!("{serial}: proxy removed."),
                Err(error) => eprintln!(
                    "{serial}: could not remove the proxy ({error}). Remove it with: \
                     adb -s {serial} shell settings put global http_proxy :0"
                ),
            }
        }
    }
}
