//! `mockeca run` and `mockeca certificate`.

use std::{
    collections::HashMap,
    error::Error,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process,
};

use mockeca_core::{
    ca::CertificateAuthority,
    hosts::{HostAction, HostPolicy},
    proxy::{self, Config},
    secrets::Keychain,
    system_proxy::{MacNetwork, Plan},
    undo::{self, Changes},
};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::mpsc,
};

use crate::{command::Options, emulators, output::Lines, simulators};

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

        // Taken back before the proxy stops: a device is never left pointing at nothing.
        let changes = change_settings(options, port, &certificate)?;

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
        if let Some(changes) = changes {
            report(&changes.undo());
        }
        running.stop().await;
        Ok(())
    })
}

/// Makes what the options ask for, keeping first what takes it back.
fn change_settings(
    options: &Options,
    port: u16,
    certificate: &str,
) -> Result<Option<Changes>, Box<dyn Error>> {
    let file = undo_file()?;
    // A file left behind is taken care of even when this run changes nothing.
    if !options.system_proxy && !options.emulator && !file.exists() {
        return Ok(None);
    }

    let mut helper = process::Command::new(std::env::current_exe()?);
    helper.arg("restore-helper").arg(&file);
    let (mut changes, failures) = Changes::start(&file, helper)?;
    report(&failures);

    if options.emulator {
        emulators::connect(&mut changes, port, certificate)?;
    }
    // Before the system proxy: a simulator that does not trust the certificate yet would fail.
    if options.simulator {
        simulators::trust(certificate)?;
    }
    if options.system_proxy {
        let plan = Plan::for_port(&MacNetwork, port)?;
        changes.will_change(plan.undo.clone())?;
        plan.apply(&MacNetwork)?;
        eprintln!(
            "This Mac is using the proxy ({}), until mockeca stops.",
            plan.service
        );
    }
    Ok(Some(changes))
}

fn report(failures: &[String]) {
    for failure in failures {
        eprintln!("Could not restore a setting. Run it yourself: {failure}");
    }
}

fn undo_file() -> Result<PathBuf, Box<dyn Error>> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/Application Support/Mockeca/undo.json"))
}

fn authority() -> Result<CertificateAuthority, Box<dyn Error>> {
    Ok(CertificateAuthority::load_or_create(
        &Keychain::certificate_authority(),
    )?)
}
