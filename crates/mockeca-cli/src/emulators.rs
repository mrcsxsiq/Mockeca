//! `--emulator`: the running Android emulators, for as long as the proxy runs.

use std::error::Error;

use mockeca_core::{
    android::{self, Adb, Connection},
    undo::Changes,
};

/// Points every running emulator at the proxy on `port` and leaves the certificate there.
pub fn connect(
    changes: &mut Changes,
    port: u16,
    certificate_pem: &str,
) -> Result<(), Box<dyn Error>> {
    let adb = Adb::find().ok_or("adb not found: install the Android SDK platform tools")?;
    let serials = android::running_emulators(&adb)?;
    if serials.is_empty() {
        return Err("no Android emulator is running".into());
    }

    // The certificate is public. It goes through a file because `adb` sends files.
    let file = std::env::temp_dir().join(format!("mockeca-ca-{}.crt", std::process::id()));
    std::fs::write(&file, certificate_pem)?;

    let connected = serials.iter().try_for_each(|serial| {
        android::send_certificate(&adb, serial, &file)?;
        let connection = Connection::plan(&adb, serial, port)?;
        changes.will_change([connection.undo(adb.path())])?;
        connection.apply(&adb)?;
        eprintln!("{}: using the proxy.", connection.serial());
        Ok::<_, Box<dyn Error>>(())
    });
    std::fs::remove_file(&file)?;
    connected?;

    eprintln!(
        "To read HTTPS, install the certificate once on the emulator: search for \
         \"CA certificate\" in Settings and pick mockeca-ca.crt in Downloads."
    );
    Ok(())
}
