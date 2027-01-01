//! `mockeca run` and `mockeca certificate`.

use std::{
    collections::HashMap,
    error::Error,
    net::{Ipv4Addr, SocketAddr},
};

use mockeca_core::{
    ca::CertificateAuthority,
    hosts::{HostAction, HostPolicy},
    proxy::{self, Config},
    secrets::Keychain,
};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::mpsc,
};

use crate::{emulators::Emulators, output::Lines};

/// Prints the certificate that devices must trust.
pub fn certificate() -> Result<(), Box<dyn Error>> {
    print!("{}", authority()?.certificate_pem());
    Ok(())
}

/// Runs the proxy until it is told to stop.
pub fn run(port: u16, read: &[String], emulator: bool) -> Result<(), Box<dyn Error>> {
    let mut hosts = HostPolicy::default();
    for host in read {
        hosts.set(host, HostAction::Read);
    }
    let config = Config {
        // Only this Mac: its simulators and emulators reach it there.
        listen: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        hosts,
        authority: authority()?,
        extra_roots: Vec::new(),
    };
    let certificate = config.authority.certificate_pem().to_owned();

    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let (sender, mut events) = mpsc::unbounded_channel();
        // Listened for before anything is changed, so that stopping always undoes it.
        let mut interrupted = signal(SignalKind::interrupt())?;
        let mut terminated = signal(SignalKind::terminate())?;
        let mut hung_up = signal(SignalKind::hangup())?;

        let running = proxy::start(config, sender).await?;
        eprintln!("Listening on {}. Ctrl-C stops.", running.address());

        // Dropped before the proxy stops: a device is never left pointing at nothing.
        let emulators = emulator
            .then(|| Emulators::connect(running.address().port(), &certificate))
            .transpose()?;

        let mut lines = Lines(HashMap::new());
        loop {
            tokio::select! {
                Some(event) = events.recv() => {
                    if let Some(line) = lines.line(event) {
                        println!("{line}");
                    }
                }
                _ = interrupted.recv() => break,
                _ = terminated.recv() => break,
                _ = hung_up.recv() => break,
            }
        }
        drop(emulators);
        running.stop().await;
        Ok(())
    })
}

fn authority() -> Result<CertificateAuthority, Box<dyn Error>> {
    Ok(CertificateAuthority::load_or_create(
        &Keychain::certificate_authority(),
    )?)
}
