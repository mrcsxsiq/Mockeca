//! `mockeca run` and `mockeca certificate`.

use std::{
    collections::HashMap,
    error::Error,
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    process,
};

use mockeca_core::{
    ca::CertificateAuthority,
    devices::{self, Devices},
    hosts::{HostAction, HostPolicy},
    proxy::{self, Config},
    secrets::Keychain,
    undo,
};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::mpsc,
};

use crate::{command::Options, output::Lines};

/// Prints the certificate that devices must trust.
pub fn certificate() -> Result<(), Box<dyn Error>> {
    print!("{}", authority()?.certificate_pem());
    Ok(())
}

/// The process that takes the changes back if `mockeca run` is killed.
pub fn restore_helper(file: &Path) {
    undo::watch(file, std::io::stdin().lock());
}

/// Runs the proxy until it is told to stop.
pub fn run(options: &Options) -> Result<(), Box<dyn Error>> {
    let mut hosts = HostPolicy::default();
    for host in &options.read {
        hosts.set(host, HostAction::Read);
    }
    let config = Config {
        // Only this Mac: its simulators and emulators reach it there.
        listen: SocketAddr::from((Ipv4Addr::LOCALHOST, options.port)),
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
        let port = running.address().port();
        eprintln!("Listening on {}. Ctrl-C stops.", running.address());

        let undo_file = devices::undo_file().ok_or("HOME is not set")?;
        let this = std::env::current_exe()?;
        let helper = move |file: &Path| {
            let mut helper = process::Command::new(&this);
            helper.arg("restore-helper").arg(file);
            helper
        };
        // Dropping it takes the changes back, also when connecting fails half way.
        let mut devices = Devices::new(undo_file, helper, port, certificate);
        connect(options, &mut devices)?;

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
        // Taken back before the proxy stops: a device is never left pointing at nothing.
        report(&devices.disconnect());
        running.stop().await;
        Ok(())
    })
}

/// Makes what the options ask for.
fn connect(options: &Options, devices: &mut Devices) -> Result<(), Box<dyn Error>> {
    devices.recover()?;
    if options.emulator {
        for serial in devices.connect_emulators()? {
            eprintln!("{serial}: using the proxy.");
        }
        eprintln!(
            "To read HTTPS, install the certificate once on the emulator: search for \
             \"CA certificate\" in Settings and pick mockeca-ca.crt in Downloads."
        );
    }
    if options.simulator {
        for name in devices.connect_simulators()? {
            eprintln!("{name}: trusts the certificate.");
        }
    }
    if options.system_proxy {
        let service = devices.use_system_proxy()?;
        eprintln!("This Mac is using the proxy ({service}), until mockeca stops.");
    }
    Ok(())
}

fn report(failures: &[String]) {
    for failure in failures {
        eprintln!("Could not restore a setting. Run it yourself: {failure}");
    }
}

fn authority() -> Result<CertificateAuthority, Box<dyn Error>> {
    Ok(CertificateAuthority::load_or_create(
        &Keychain::certificate_authority(),
    )?)
}
