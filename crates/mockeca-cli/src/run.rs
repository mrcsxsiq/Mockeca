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
    devices::{self, Devices},
    hosts::{HostAction, HostPolicy},
    project::{Project, Unmatched},
    proxy::{self, Config, Decision, Event, NO_MOCK, RunningProxy},
    secrets::InMemory,
    undo,
};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::mpsc,
};

use crate::{Failure, command::Options, output::Lines, report::Report};

/// Prints the certificate that devices must trust.
#[cfg(target_os = "macos")]
pub fn certificate() -> Result<(), Box<dyn Error>> {
    print!("{}", kept_authority()?.certificate_pem());
    Ok(())
}

/// The certificate authority that is kept between runs lives in the Keychain.
#[cfg(not(target_os = "macos"))]
pub fn certificate() -> Result<(), Box<dyn Error>> {
    Err("no certificate is kept on this system: run with --new-certificate FILE".into())
}

/// The process that takes the changes back if `mockeca run` is killed.
pub fn restore_helper(file: &Path) {
    undo::watch(file, std::io::stdin().lock());
}

/// The project named on the command line, as the options change it.
fn project(options: &Options) -> Result<Option<(Project, PathBuf)>, Failure> {
    let Some(folder) = &options.project else {
        return Ok(None);
    };
    let folder = PathBuf::from(folder);
    let mut project = Project::load(&folder).map_err(|error| Failure::Run(error.into()))?;
    if let Some(name) = &options.scenario
        && !project
            .scenarios
            .iter()
            .any(|scenario| scenario.name == *name)
    {
        let names: Vec<_> = project
            .scenarios
            .iter()
            .map(|scenario| scenario.name.as_str())
            .collect();
        return Err(Failure::Usage(format!(
            "there is no scenario \"{name}\". The project has: {}",
            names.join(", ")
        )));
    }
    // It holds whatever the project and its scenarios say.
    if let Some(policy) = &options.unmatched {
        let scenarios = project.scenarios.iter_mut();
        let policies = scenarios.map(|scenario| &mut scenario.unmatched);
        for old in policies.chain([&mut project.settings.unmatched]) {
            *old = match (&*old, policy) {
                // The status that the project chose for its error stays.
                (Unmatched::Error { status }, Unmatched::Error { .. }) => {
                    Unmatched::Error { status: *status }
                }
                _ => policy.clone(),
            };
        }
    }
    Ok(Some((project, folder)))
}

/// The status of the unmatched error, which is also what a breakpoint gets: without a window,
/// nobody can answer it.
fn error_status(project: Option<&Project>, scenario: Option<&str>) -> u16 {
    let Some(project) = project else {
        return 501;
    };
    let own = project
        .scenarios
        .iter()
        .find(|known| scenario == Some(known.name.as_str()))
        .map(|scenario| &scenario.unmatched);
    own.into_iter()
        .chain([&project.settings.unmatched])
        .find_map(|policy| match policy {
            Unmatched::Error { status } => Some(*status),
            _ => None,
        })
        .unwrap_or(501)
}

/// Runs the proxy until it is told to stop.
pub fn run(options: &Options) -> Result<(), Failure> {
    let loaded = project(options)?;
    serve(options, loaded).map_err(Failure::Run)
}

fn serve(options: &Options, loaded: Option<(Project, PathBuf)>) -> Result<(), Box<dyn Error>> {
    let mut hosts = HostPolicy::default();
    for host in &options.read {
        hosts.set(host, HostAction::Read);
    }
    let config = Config {
        // Only this computer: its simulators and emulators reach it there.
        listen: SocketAddr::from((Ipv4Addr::LOCALHOST, options.port)),
        hosts,
        authority: authority(options)?,
        extra_roots: Vec::new(),
    };
    let certificate = config.authority.certificate_pem().to_owned();
    if let Some(file) = &options.new_certificate {
        // The certificate only: its key stays in memory and ends with this run.
        std::fs::write(file, &certificate).map_err(|error| format!("{file}: {error}"))?;
    }

    let runtime = tokio::runtime::Runtime::new()?;
    let report = runtime.block_on(async {
        let (sender, mut events) = mpsc::unbounded_channel();
        // Listened for before anything is changed, so that stopping always undoes it.
        let mut interrupted = signal(SignalKind::interrupt())?;
        let mut terminated = signal(SignalKind::terminate())?;
        let mut hung_up = signal(SignalKind::hangup())?;

        let running = proxy::start(config, sender).await?;
        let port = running.address().port();
        let mut status = 501;
        if let Some((project, folder)) = loaded {
            status = error_status(Some(&project), options.scenario.as_deref());
            running.set_project(project, folder);
            running.set_scenario(options.scenario.as_deref());
        }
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

        let mut seen = Seen {
            lines: Lines(HashMap::new()),
            report: Report::default(),
            status,
        };
        loop {
            tokio::select! {
                Some(event) = events.recv() => seen.take(event, &running),
                _ = interrupted.recv() => break,
                _ = terminated.recv() => break,
                _ = hung_up.recv() => break,
            }
        }
        // Taken back before the proxy stops: a device is never left pointing at nothing.
        not_restored(&devices.disconnect());
        while let Ok(event) = events.try_recv() {
            seen.take(event, &running);
        }
        let report = options
            .report
            .is_some()
            .then(|| seen.report.json(&running.unused_mocks()));
        running.stop().await;
        Ok::<_, Box<dyn Error>>(report)
    })?;
    // Written outside the runtime, after the proxy stopped: a blocking write holds nobody there.
    if let (Some(file), Some(report)) = (&options.report, report) {
        std::fs::write(file, report).map_err(|error| format!("{file}: {error}"))?;
    }
    Ok(())
}

/// What is done with the events of a run.
struct Seen {
    lines: Lines,
    report: Report,
    /// For the requests that a breakpoint stops.
    status: u16,
}

impl Seen {
    fn take(&mut self, event: Event, running: &RunningProxy) {
        self.report.see(&event);
        if let Event::Held { id, .. } = event {
            let status = self.status;
            running.decide(
                id,
                Decision::Answer {
                    status,
                    body: NO_MOCK.to_owned(),
                },
            );
        }
        if let Some(line) = self.lines.line(event) {
            println!("{line}");
        }
    }
}

/// Makes what the options ask for.
fn connect(options: &Options, devices: &mut Devices) -> Result<(), Box<dyn Error>> {
    devices.recover()?;
    if options.emulator {
        // One port for all of them: the command line does not tell them apart.
        let port = devices.port();
        for emulator in devices.connect_emulators(|_| Ok(port))? {
            eprintln!("{}: using the proxy.", emulator.serial);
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

fn not_restored(failures: &[String]) {
    for failure in failures {
        eprintln!("Could not restore a setting. Run it yourself: {failure}");
    }
}

/// The authority of this run: a new one when asked for, and always where nothing keeps one.
fn authority(options: &Options) -> Result<CertificateAuthority, Box<dyn Error>> {
    if options.new_certificate.is_none() && cfg!(target_os = "macos") {
        return kept_authority();
    }
    Ok(CertificateAuthority::load_or_create(&InMemory::default())?)
}

#[cfg(target_os = "macos")]
fn kept_authority() -> Result<CertificateAuthority, Box<dyn Error>> {
    Ok(CertificateAuthority::load_or_create(
        &mockeca_core::secrets::Keychain::certificate_authority(),
    )?)
}

#[cfg(not(target_os = "macos"))]
fn kept_authority() -> Result<CertificateAuthority, Box<dyn Error>> {
    Err("no certificate is kept on this system".into())
}
