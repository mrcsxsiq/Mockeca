//! Surface of the engine that the macOS app calls.

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use mockeca_core::{
    ca::CertificateAuthority,
    devices::{self, Devices},
    hosts::{HostAction, HostPolicy},
    proxy::{self, Breakpoint, Config, Decision, Event, RunningProxy},
    undo,
};
use tokio::{runtime::Runtime, sync::mpsc};

uniffi::setup_scaffolding!();

/// Events are handed over together, about this often, so that a burst does not flood the app.
const BATCH: Duration = Duration::from_millis(50);

/// Version of the engine linked into the app.
#[uniffi::export]
pub fn engine_version() -> String {
    mockeca_core::version().to_owned()
}

/// What the app does when started as `restore-helper`: it waits for the app that started it to
/// end and takes back what that one changed.
#[uniffi::export]
pub fn restore_helper(file: String) {
    undo::watch(Path::new(&file), std::io::stdin().lock());
}

/// [`mockeca_core::proxy::Event`] as the app sees it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TrafficEvent {
    Request {
        id: u64,
        method: String,
        scheme: String,
        host: String,
        port: Option<u16>,
        target: String,
        at: SystemTime,
    },
    Response {
        id: u64,
        status: u16,
    },
    Held {
        id: u64,
    },
    GaveUp {
        id: u64,
    },
    Answered {
        id: u64,
        status: u16,
    },
    Failed {
        id: u64,
        reason: String,
    },
    PassedThrough {
        host: String,
        listed: bool,
    },
    Blocked {
        host: String,
    },
}

impl TrafficEvent {
    /// `None` for what the app has no screen for yet.
    fn of(event: Event) -> Option<Self> {
        Some(match event {
            Event::Request {
                id,
                method,
                scheme,
                host,
                port,
                target,
                at,
            } => Self::Request {
                id,
                method,
                scheme,
                host,
                port,
                target,
                at,
            },
            Event::Response { id, status } => Self::Response { id, status },
            Event::Held { id, .. } => Self::Held { id },
            Event::GaveUp { id } => Self::GaveUp { id },
            Event::Answered { id, status, .. } => Self::Answered { id, status },
            // The log screen comes later, and the app cannot open a project yet, which is what
            // drops connections.
            Event::Dropped { .. } | Event::Stalled { .. } | Event::Log { .. } => return None,
            Event::Failed { id, reason } => Self::Failed { id, reason },
            Event::PassedThrough { host, listed } => Self::PassedThrough { host, listed },
            Event::Blocked { host } => Self::Blocked { host },
        })
    }
}

/// Implemented by the app.
#[uniffi::export(with_foreign)]
pub trait TrafficListener: Send + Sync {
    fn received(&self, events: Vec<TrafficEvent>);
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum EngineError {
    #[error("{0}")]
    Failed(String),
}

fn failed(error: impl std::fmt::Display) -> EngineError {
    EngineError::Failed(error.to_string())
}

/// The proxy and the devices connected to it. Its calls can take seconds: the app makes them
/// away from the main thread.
#[derive(uniffi::Object)]
pub struct Engine {
    runtime: Runtime,
    proxy: Mutex<Option<RunningProxy>>,
    devices: Mutex<Option<Devices>>,
}

#[uniffi::export]
impl Engine {
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, EngineError> {
        Ok(Arc::new(Self {
            runtime: Runtime::new().map_err(failed)?,
            proxy: Mutex::default(),
            devices: Mutex::default(),
        }))
    }

    /// Starts the proxy, which listens on this Mac only, and returns its port.
    pub fn start(&self, port: u16, listener: Arc<dyn TrafficListener>) -> Result<u16, EngineError> {
        let authority = authority()?;
        let certificate = authority.certificate_pem().to_owned();
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            hosts: HostPolicy::default(),
            authority,
            extra_roots: Vec::new(),
        };
        let (sender, events) = mpsc::unbounded_channel();
        let proxy = self
            .runtime
            .block_on(proxy::start(config, sender))
            .map_err(failed)?;
        let port = proxy.address().port();
        self.runtime.spawn(forward(events, listener));
        *lock(&self.proxy) = Some(proxy);

        // The app is its own helper: see `restore_helper`.
        let app = std::env::current_exe().map_err(failed)?;
        let helper = move |file: &Path| {
            let mut helper = Command::new(&app);
            helper.arg("restore-helper").arg(file);
            helper
        };
        let undo_file = devices::undo_file().ok_or_else(|| failed("HOME is not set"))?;
        let mut devices = Devices::new(undo_file, helper, port, certificate);
        devices.recover().map_err(failed)?;
        *lock(&self.devices) = Some(devices);
        Ok(port)
    }

    /// Decrypts `host` on the connections made from now on.
    pub fn read_host(&self, host: String) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_host(&host, HostAction::Read);
        }
    }

    /// Holds the requests to `path`, whatever their query, or stops holding them.
    pub fn set_breakpoint(&self, method: String, host: String, path: String, on: bool) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            let breakpoint = Breakpoint { method, host, path };
            proxy.set_breakpoint(breakpoint, on);
        }
    }

    /// Sends a held request to the server. `false` when the app is no longer waiting.
    pub fn continue_request(&self, id: u64) -> bool {
        self.decide(id, Decision::Continue)
    }

    /// Answers a held request with this JSON. `false` when the app is no longer waiting.
    pub fn answer_request(&self, id: u64, status: u16, body: String) -> bool {
        self.decide(id, Decision::Answer { status, body })
    }

    /// Returns the serial numbers of the Android emulators connected.
    pub fn connect_emulators(&self) -> Result<Vec<String>, EngineError> {
        self.with_devices(Devices::connect_emulators)
    }

    /// Returns the names of the iOS simulators connected.
    pub fn connect_simulators(&self) -> Result<Vec<String>, EngineError> {
        self.with_devices(Devices::connect_simulators)
    }

    /// Takes back what connecting changed. Returns the commands that failed.
    pub fn disconnect(&self) -> Vec<String> {
        lock(&self.devices)
            .as_mut()
            .map(Devices::disconnect)
            .unwrap_or_default()
    }

    /// Disconnects the devices and stops the proxy. Returns the commands that failed.
    pub fn stop(&self) -> Vec<String> {
        // Devices first: they are never left pointing at a proxy that is gone.
        let failures = self.disconnect();
        *lock(&self.devices) = None;
        if let Some(proxy) = lock(&self.proxy).take() {
            self.runtime.block_on(proxy.stop());
        }
        failures
    }
}

impl Engine {
    fn decide(&self, id: u64, decision: Decision) -> bool {
        lock(&self.proxy)
            .as_ref()
            .is_some_and(|proxy| proxy.decide(id, decision))
    }

    fn with_devices<T>(
        &self,
        connect: impl FnOnce(&mut Devices) -> Result<T, devices::DeviceError>,
    ) -> Result<T, EngineError> {
        let mut devices = lock(&self.devices);
        let devices = devices
            .as_mut()
            .ok_or_else(|| failed("the proxy is not running"))?;
        connect(devices).map_err(failed)
    }
}

#[cfg(target_os = "macos")]
fn authority() -> Result<CertificateAuthority, EngineError> {
    let keychain = mockeca_core::secrets::Keychain::certificate_authority();
    CertificateAuthority::load_or_create(&keychain).map_err(failed)
}

#[cfg(not(target_os = "macos"))]
fn authority() -> Result<CertificateAuthority, EngineError> {
    Err(failed("the certificate authority needs macOS"))
}

/// A lock that a panic elsewhere does not make unusable: the devices must still be given back.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hands the events to the app in batches.
async fn forward(mut events: mpsc::UnboundedReceiver<Event>, listener: Arc<dyn TrafficListener>) {
    while let Some(first) = events.recv().await {
        tokio::time::sleep(BATCH).await;
        let mut batch: Vec<TrafficEvent> = TrafficEvent::of(first).into_iter().collect();
        while let Ok(event) = events.try_recv() {
            batch.extend(TrafficEvent::of(event));
        }
        if !batch.is_empty() {
            listener.received(batch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_engine_version() {
        assert_eq!(engine_version(), mockeca_core::version());
    }

    #[derive(Default)]
    struct Batches(Mutex<Vec<usize>>);

    impl TrafficListener for Batches {
        fn received(&self, events: Vec<TrafficEvent>) {
            lock(&self.0).push(events.len());
        }
    }

    #[tokio::test]
    async fn events_that_come_together_are_handed_over_together() {
        let (sender, events) = mpsc::unbounded_channel();
        for id in 0..100 {
            sender.send(Event::Response { id, status: 200 }).unwrap();
        }
        drop(sender);
        let batches = Arc::new(Batches::default());

        forward(events, batches.clone()).await;

        assert_eq!(*lock(&batches.0), [100]);
    }
}
