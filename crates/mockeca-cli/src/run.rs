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
use tokio::{signal, sync::mpsc};

use crate::output::Lines;

/// Prints the certificate that devices must trust.
pub fn certificate() -> Result<(), Box<dyn Error>> {
    print!("{}", authority()?.certificate_pem());
    Ok(())
}

/// Runs the proxy until Ctrl-C.
pub fn run(port: u16, read: &[String]) -> Result<(), Box<dyn Error>> {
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

    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let (sender, mut events) = mpsc::unbounded_channel();
        let running = proxy::start(config, sender).await?;
        eprintln!("Listening on {}. Ctrl-C stops.", running.address());

        let mut lines = Lines(HashMap::new());
        let interrupted = signal::ctrl_c();
        tokio::pin!(interrupted);
        loop {
            tokio::select! {
                Some(event) = events.recv() => {
                    if let Some(line) = lines.line(event) {
                        println!("{line}");
                    }
                }
                stop = &mut interrupted => {
                    stop?;
                    break;
                }
            }
        }
        running.stop().await;
        Ok(())
    })
}

fn authority() -> Result<CertificateAuthority, Box<dyn Error>> {
    Ok(CertificateAuthority::load_or_create(
        &Keychain::certificate_authority(),
    )?)
}
