//! Surface of the engine that the macOS app calls.

use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use mockeca_core::{
    ca::CertificateAuthority,
    devices::{self, Devices},
    hosts::{HostAction, HostPolicy},
    project::{Project, Snapshot, Unmatched},
    proxy::{self, Breakpoint, By, Config, Decision, Event, Origin, RunningProxy, Side},
    undo,
};
use tokio::{runtime::Runtime, sync::mpsc, task::AbortHandle};

mod details;

pub use details::{
    AnswerDetails, BodyText, ExchangeDetails, MessageDetails, NameValue, PhaseDetails, PhaseKind,
};

uniffi::setup_scaffolding!();

/// Events are handed over together, about this often, so that a burst does not flood the app.
/// The app draws its window again for each batch, which takes tens of milliseconds with a full table.
const BATCH: Duration = Duration::from_millis(250);

/// How often the files of the open project are looked at.
const LOOK: Duration = Duration::from_millis(500);

/// The line, from 1, where the text stops being JSON. `None` when it is JSON.
#[uniffi::export]
pub fn json_error_line(text: &str) -> Option<u32> {
    mockeca_core::editor::error_line(text).map(|line| u32::try_from(line).unwrap_or(u32::MAX))
}

/// The JSON indented, its numbers and strings as they were. `None` when it is not JSON.
#[uniffi::export]
pub fn json_formatted(text: &str) -> Option<String> {
    mockeca_core::editor::format(text)
}

/// The JSON with no space between its parts. `None` when it is not JSON.
#[uniffi::export]
pub fn json_compacted(text: &str) -> Option<String> {
    mockeca_core::editor::compact(text)
}

/// The text with made up values in place of its dynamic ones.
#[uniffi::export]
pub fn json_preview(text: &str) -> String {
    mockeca_core::editor::preview(text)
}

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
        /// The port of this Mac it arrived at, which says from which device.
        via: u16,
        at: SystemTime,
    },
    /// The app has the whole answer of a request.
    Done {
        id: u64,
        duration_ms: u64,
        /// Bytes of the body, as they went.
        size: u64,
        content_type: Option<String>,
    },
    Response {
        id: u64,
        status: u16,
    },
    Held {
        id: u64,
        /// With the answer ready, and not before the server.
        at_response: bool,
        /// By a breakpoint set in the app, which the app can remove.
        removable: bool,
    },
    GaveUp {
        id: u64,
    },
    Answered {
        id: u64,
        status: u16,
        by: AnsweredBy,
    },
    /// The connection was closed with no answer, on purpose.
    Dropped {
        id: u64,
        by: AnsweredBy,
    },
    /// The request is kept and will never be answered, on purpose.
    Stalled {
        id: u64,
        by: AnsweredBy,
    },
    /// The files of the open project changed and were read again.
    ProjectChanged,
    /// The open project changed and cannot be read. The version read before stays in use.
    ProjectProblem {
        reason: String,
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

/// [`mockeca_core::project::Unmatched`] as the app sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, uniffi::Enum)]
pub enum UnmatchedPolicy {
    #[default]
    Pass,
    Error {
        status: u16,
    },
    Drop,
    Breakpoint,
}

impl From<Unmatched> for UnmatchedPolicy {
    fn from(unmatched: Unmatched) -> Self {
        match unmatched {
            Unmatched::Pass => Self::Pass,
            Unmatched::Error { status } => Self::Error { status },
            Unmatched::Drop => Self::Drop,
            Unmatched::Breakpoint => Self::Breakpoint,
        }
    }
}

impl From<UnmatchedPolicy> for Unmatched {
    fn from(policy: UnmatchedPolicy) -> Self {
        match policy {
            UnmatchedPolicy::Pass => Self::Pass,
            UnmatchedPolicy::Error { status } => Self::Error { status },
            UnmatchedPolicy::Drop => Self::Drop,
            UnmatchedPolicy::Breakpoint => Self::Breakpoint,
        }
    }
}

/// A device that was connected.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ConnectedDevice {
    pub name: String,
    /// The port of this Mac its requests arrive at.
    pub port: u16,
}

/// [`mockeca_core::session::Summary`] as the app sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct ProjectSummary {
    pub endpoints: u32,
    /// Endpoints that something other than the server answers right now.
    pub mocked: u32,
    pub rules: u32,
    pub scenarios: Vec<String>,
    /// The policy in force: that of the active scenario, or else that of the project.
    pub unmatched: UnmatchedPolicy,
}

/// [`mockeca_core::proxy::By`] as the app sees it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AnsweredBy {
    /// The JSON given at a breakpoint.
    Popup,
    Mock {
        name: String,
    },
    Rule {
        name: String,
    },
    Scenario {
        name: String,
    },
    /// The unmatched policy.
    NoMock,
}

impl From<By> for AnsweredBy {
    fn from(by: By) -> Self {
        match by {
            By::Popup => Self::Popup,
            By::Mock(name) => Self::Mock { name },
            By::Rule(name) => Self::Rule { name },
            By::Scenario(name) => Self::Scenario { name },
            By::NoMock => Self::NoMock,
        }
    }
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
                via,
                at,
            } => Self::Request {
                id,
                method,
                scheme,
                host,
                port,
                target,
                via,
                at,
            },
            Event::Done {
                id,
                duration,
                size,
                content_type,
            } => Self::Done {
                id,
                duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
                size,
                content_type,
            },
            Event::Response { id, status } => Self::Response { id, status },
            Event::Held { id, side, origin } => Self::Held {
                id,
                at_response: side == Side::Response,
                removable: origin == Origin::App,
            },
            Event::GaveUp { id } => Self::GaveUp { id },
            Event::Answered { id, status, by } => Self::Answered {
                id,
                status,
                by: by.into(),
            },
            Event::Dropped { id, by } => Self::Dropped { id, by: by.into() },
            Event::Stalled { id, by } => Self::Stalled { id, by: by.into() },
            // The log screen comes later.
            Event::Log { .. } => return None,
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
    proxy: Arc<Mutex<Option<RunningProxy>>>,
    devices: Mutex<Option<Devices>>,
    listener: Mutex<Option<Arc<dyn TrafficListener>>>,
    /// Reloads the open project when its files change.
    watcher: Mutex<Option<AbortHandle>>,
    /// The port of each emulator connected so far, by serial number.
    ports: Mutex<HashMap<String, u16>>,
}

#[uniffi::export]
impl Engine {
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, EngineError> {
        Ok(Arc::new(Self {
            runtime: Runtime::new().map_err(failed)?,
            proxy: Arc::default(),
            devices: Mutex::default(),
            listener: Mutex::default(),
            watcher: Mutex::default(),
            ports: Mutex::default(),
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
        *lock(&self.listener) = Some(listener.clone());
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

    /// Answers with the mocks, rules and scenarios of the project in `folder`, and reads it
    /// again whenever its files change.
    pub fn open_project(&self, folder: String) -> Result<(), EngineError> {
        let folder = PathBuf::from(folder);
        // Looked at before it is read, so that a change made in between is not missed.
        let seen = Snapshot::of(&folder);
        let project = Project::load(&folder).map_err(failed)?;
        let listener = lock(&self.listener).clone();
        let listener = listener.ok_or_else(|| failed("the proxy is not running"))?;
        self.close_project();
        use_project(&self.proxy, project, &folder);

        let proxy = self.proxy.clone();
        let reload = move |loaded: Result<Project, String>, folder: &Path| match loaded {
            Ok(project) => {
                use_project(&proxy, project, folder);
                listener.received(vec![TrafficEvent::ProjectChanged]);
            }
            Err(reason) => listener.received(vec![TrafficEvent::ProjectProblem { reason }]),
        };
        let watcher = self.runtime.spawn(watch(folder, seen, reload));
        *lock(&self.watcher) = Some(watcher.abort_handle());
        Ok(())
    }

    /// Stops using a project: everything goes to the server again.
    pub fn close_project(&self) {
        if let Some(watcher) = lock(&self.watcher).take() {
            watcher.abort();
        }
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.close_project();
        }
    }

    /// What the open project holds. Empty when there is none.
    pub fn summary(&self) -> ProjectSummary {
        let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
        let proxy = lock(&self.proxy);
        let Some(summary) = proxy.as_ref().map(RunningProxy::summary) else {
            return ProjectSummary::default();
        };
        ProjectSummary {
            endpoints: count(summary.endpoints),
            mocked: count(summary.mocked),
            rules: count(summary.rules),
            scenarios: summary.scenarios,
            unmatched: summary.unmatched.into(),
        }
    }

    /// Changes what happens to a request with no mock, also in the open project.
    pub fn set_unmatched(&self, policy: UnmatchedPolicy) -> Result<(), EngineError> {
        match lock(&self.proxy).as_ref() {
            Some(proxy) => proxy.set_unmatched(policy.into()).map_err(failed),
            None => Ok(()),
        }
    }

    /// Makes a scenario of the project the active one, or none. `false` when there is no such
    /// scenario, and then nothing changes.
    pub fn set_scenario(&self, name: Option<String>) -> bool {
        lock(&self.proxy)
            .as_ref()
            .is_some_and(|proxy| proxy.set_scenario(name.as_deref()))
    }

    /// With the mocks off, everything goes to the server. Breakpoints still work.
    pub fn set_mocks_active(&self, active: bool) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_mocks_active(active);
        }
    }

    /// With the breakpoints off, nothing stops.
    pub fn set_breakpoints_active(&self, active: bool) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_breakpoints_active(active);
        }
    }

    /// While paused, traffic goes straight to the server, unseen.
    pub fn set_paused(&self, paused: bool) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_paused(paused);
        }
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

    /// What was said in the exchange `id`. `None` when it is not remembered.
    pub fn details(&self, id: u64) -> Option<ExchangeDetails> {
        let (record, curl) = {
            let proxy = lock(&self.proxy);
            let proxy = proxy.as_ref()?;
            (proxy.record(id)?, proxy.curl(id)?)
        };
        // Read outside the lock: a large body takes a moment to decompress.
        Some(ExchangeDetails::of(&record, curl))
    }

    /// Forgets what was said in every exchange.
    pub fn clear_details(&self) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.clear_records();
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

    /// Connects the Android emulators, each on a port of its own.
    pub fn connect_emulators(&self) -> Result<Vec<ConnectedDevice>, EngineError> {
        let connected =
            self.with_devices(|devices| devices.connect_emulators(|serial| self.port_of(serial)))?;
        Ok(connected
            .into_iter()
            .map(|emulator| ConnectedDevice {
                name: emulator.name,
                port: emulator.port,
            })
            .collect())
    }

    /// Connects the iOS simulators. They share the proxy of the Mac, and so its port.
    pub fn connect_simulators(&self) -> Result<Vec<ConnectedDevice>, EngineError> {
        let port = lock(&self.proxy)
            .as_ref()
            .map(|proxy| proxy.address().port());
        let port = port.ok_or_else(|| failed("the proxy is not running"))?;
        let names = self.with_devices(Devices::connect_simulators)?;
        Ok(names
            .into_iter()
            .map(|name| ConnectedDevice { name, port })
            .collect())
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
        self.close_project();
        if let Some(proxy) = lock(&self.proxy).take() {
            self.runtime.block_on(proxy.stop());
        }
        lock(&self.ports).clear();
        failures
    }
}

impl Engine {
    /// The port of an emulator, opened the first time it connects.
    fn port_of(&self, serial: &str) -> io::Result<u16> {
        let mut ports = lock(&self.ports);
        if let Some(port) = ports.get(serial) {
            return Ok(*port);
        }
        let mut proxy = lock(&self.proxy);
        let proxy = proxy
            .as_mut()
            .ok_or_else(|| io::Error::other("the proxy is not running"))?;
        let port = self
            .runtime
            .block_on(proxy.listen())
            .map_err(io::Error::other)?;
        ports.insert(serial.to_owned(), port);
        Ok(port)
    }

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

fn use_project(proxy: &Mutex<Option<RunningProxy>>, project: Project, folder: &Path) {
    if let Some(proxy) = lock(proxy).as_ref() {
        proxy.set_project(project, folder.to_owned());
    }
}

/// Reads the project again each time its files change, and hands over what came out.
async fn watch(
    folder: PathBuf,
    mut seen: Snapshot,
    reload: impl Fn(Result<Project, String>, &Path),
) {
    loop {
        tokio::time::sleep(LOOK).await;
        let now = Snapshot::of(&folder);
        if now != seen {
            seen = now;
            let loaded = Project::load(&folder).map_err(|error| error.to_string());
            reload(loaded, &folder);
        }
    }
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

    #[tokio::test(start_paused = true)]
    async fn a_project_is_read_again_when_its_files_change() {
        let folder = std::env::temp_dir().join(format!("mockeca-watch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |text: &str| std::fs::write(folder.join("project.json"), text).unwrap();
        write(r#"{"version": 1}"#);
        let (sender, mut loaded) = mpsc::unbounded_channel();
        let watched = folder.clone();
        let watcher = tokio::spawn(watch(watched, Snapshot::of(&folder), move |project, _| {
            sender
                .send(project.map(|project| project.settings))
                .unwrap()
        }));

        tokio::time::sleep(LOOK * 3).await;
        assert!(loaded.try_recv().is_err(), "nothing changed");

        write(r#"{"version": 1, "mask": ["x-session"]}"#);
        assert_eq!(loaded.recv().await.unwrap().unwrap().mask, ["x-session"]);

        write("{ half written");
        let problem = loaded.recv().await.unwrap().unwrap_err();
        assert!(problem.contains("project.json"), "{problem}");

        watcher.abort();
        std::fs::remove_dir_all(&folder).unwrap();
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
