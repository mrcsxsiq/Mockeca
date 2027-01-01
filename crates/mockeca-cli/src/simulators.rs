//! `--simulator`: the booted iOS simulators. They use the proxy of the Mac, which `run` turns
//! on; here they are made to trust the certificate.

use std::error::Error;

use mockeca_core::simulator::{self, Simctl};

pub fn trust(certificate_pem: &str) -> Result<(), Box<dyn Error>> {
    let booted = simulator::booted(&Simctl)?;
    if booted.is_empty() {
        return Err("no iOS simulator is booted".into());
    }

    // The certificate is public. It goes through a file because `simctl` reads one.
    let file = std::env::temp_dir().join(format!("mockeca-ca-{}.pem", std::process::id()));
    std::fs::write(&file, certificate_pem)?;

    let trusted = booted.iter().try_for_each(|device| {
        simulator::trust_certificate(&Simctl, device, &file)?;
        eprintln!("{}: trusts the certificate.", device.name);
        Ok::<_, Box<dyn Error>>(())
    });
    std::fs::remove_file(&file)?;
    trusted
}
