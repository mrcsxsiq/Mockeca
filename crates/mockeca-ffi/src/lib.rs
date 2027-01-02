//! Surface of the engine that the macOS app calls.

use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::AtomicBool},
    time::{Duration, SystemTime},
};

use mockeca_core::{
    approvals::Approvals,
    ca::CertificateAuthority,
    capture::{Direction, LiveKind, Record},
    devices::{self, Devices},
    hosts::{HostAction, HostPolicy},
    next::{Answer, Unusable},
    project::{Project, Snapshot, Unmatched},
    proxy::{
        self, Breakpoint, By, CompanyProxy, Config, Decision, Event, Origin, RunningProxy, Side,
    },
    undo,
};
use tokio::{runtime::Runtime, sync::mpsc, task::AbortHandle};

mod details;
mod endpoints;
mod export;
mod import;
mod live;
mod network;
mod next;
mod popup;
mod profiles;
mod recordings;
mod rules;
mod scenarios;
mod setup;
mod steps;

pub use details::{
    AnswerDetails, BodyText, ExchangeDetails, MessageDetails, NameValue, PhaseDetails, PhaseKind,
};
pub use export::{ExportFormat, ExportInclude};
pub use import::{ImportChoice, ImportItem, ImportPreview, ImportSource, ImportWay};
pub use network::{DeviceInfo, NetworkAddress};
pub use next::{FailureKind, MockChoice, MockDetails, MockRef, NextAnswer, NextTime};
pub use popup::{HeldAnswer, RequestChanges, ResponseChanges};
pub use profiles::{DeviceKey, DeviceNetwork, DeviceOptions};
pub use steps::{ChosenBy, LogStep};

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
        /// The address of the device of the network that sent it.
        from: Option<String>,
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
    /// A WebSocket or a stream of events is open, under the id of its request.
    Opened {
        id: u64,
        kind: ConnectionKind,
        host: String,
        /// Path and query.
        target: String,
    },
    /// A message went through a connection that stays open.
    Message {
        id: u64,
        /// From 1.
        seq: u64,
        to_app: bool,
        at: SystemTime,
        size: u64,
        /// False for a binary message.
        text: bool,
        /// The start of a text message.
        preview: String,
        /// The app gets it only when it is released.
        held: bool,
        /// The user made it up.
        simulated: bool,
    },
    /// A held message went on to the app, perhaps edited.
    Released {
        id: u64,
        seq: u64,
        size: u64,
        preview: String,
    },
    Discarded {
        id: u64,
        seq: u64,
    },
    Closed {
        id: u64,
    },
    /// A line of the log.
    Step {
        id: u64,
        /// Since the request arrived.
        after_ms: u64,
        step: LogStep,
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
    /// A device of the network that the user did not decide about tried to use the proxy.
    DeviceAsks {
        address: String,
        name: String,
    },
    /// An app did not accept the certificate it was shown for a host.
    Refused {
        host: String,
        /// The address of the device, when it is not this Mac.
        from: Option<String>,
        /// The port of this Mac it arrived at.
        via: u16,
        /// Whether the device accepted the certificate for other requests, so the app pins.
        trusted: bool,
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

/// What the list of projects says of one.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProjectCard {
    /// The hosts it reads.
    pub hosts: Vec<String>,
    pub endpoints: u32,
    pub rules: u32,
}

/// Reads the project in `folder` without opening it. `None` when it is not one that can be read.
#[uniffi::export]
pub fn project_card(folder: &str) -> Option<ProjectCard> {
    let project = Project::load(Path::new(folder)).ok()?;
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    let hosts = project.settings.hosts.into_iter();
    Some(ProjectCard {
        hosts: hosts
            .filter(|host| host.action == HostAction::Read)
            .map(|host| host.pattern)
            .collect(),
        endpoints: count(project.endpoints.len()),
        rules: count(project.rules.len()),
    })
}

/// [`mockeca_core::capture::LiveKind`] as the app sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConnectionKind {
    WebSocket,
    ServerEvents,
}

impl From<LiveKind> for ConnectionKind {
    fn from(kind: LiveKind) -> Self {
        match kind {
            LiveKind::WebSocket => Self::WebSocket,
            LiveKind::Events => Self::ServerEvents,
        }
    }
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
    /// The network profile of the device lost the request.
    Network {
        profile: DeviceNetwork,
    },
}

impl From<By> for AnsweredBy {
    fn from(by: By) -> Self {
        match by {
            By::Popup => Self::Popup,
            By::Mock(name) => Self::Mock { name },
            By::Rule(name) => Self::Rule { name },
            By::Scenario(name) => Self::Scenario { name },
            By::NoMock => Self::NoMock,
            By::Network(profile) => Self::Network {
                profile: profile.into(),
            },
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
                from,
                at,
            } => Self::Request {
                id,
                method,
                scheme,
                host,
                port,
                target,
                via,
                from: from.map(|address| address.to_string()),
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
            Event::Opened {
                id,
                kind,
                host,
                target,
            } => Self::Opened {
                id,
                kind: kind.into(),
                host,
                target,
            },
            Event::Message {
                id,
                seq,
                direction,
                at,
                size,
                text,
                preview,
                held,
                simulated,
            } => Self::Message {
                id,
                seq,
                to_app: direction == Direction::ToApp,
                at,
                size,
                text,
                preview,
                held,
                simulated,
            },
            Event::Released {
                id,
                seq,
                size,
                preview,
            } => Self::Released {
                id,
                seq,
                size,
                preview,
            },
            Event::Discarded { id, seq } => Self::Discarded { id, seq },
            Event::Closed { id } => Self::Closed { id },
            Event::Log { id, step, after } => Self::Step {
                id,
                after_ms: u64::try_from(after.as_millis()).unwrap_or(u64::MAX),
                step: step.into(),
            },
            Event::Failed { id, reason } => Self::Failed { id, reason },
            Event::PassedThrough { host, listed } => Self::PassedThrough { host, listed },
            Event::Blocked { host } => Self::Blocked { host },
            Event::DeviceAsks { address, name } => Self::DeviceAsks {
                address: address.to_string(),
                name,
            },
            Event::Refused {
                host,
                from,
                via,
                trusted,
            } => Self::Refused {
                host,
                from: from.map(|address| address.to_string()),
                via,
                trusted,
            },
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
    /// Whether the app shows how to connect a device of the network.
    connecting_device: AtomicBool,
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
            connecting_device: AtomicBool::new(false),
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
        let undo_file = devices::undo_file().ok_or_else(|| failed("HOME is not set"))?;
        proxy.set_approvals(Approvals::load(&undo_file.with_file_name("devices.json")));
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
        let mut devices = Devices::new(undo_file, helper, port, certificate);
        devices.recover().map_err(failed)?;
        *lock(&self.devices) = Some(devices);
        // A device allowed before finds the proxy again. A network that refuses it must not
        // stop the app from starting.
        let _ = self.follow_network();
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

    /// Makes a project of a folder that is empty or new, which reads `hosts`. One that is a
    /// project already stays, and reads them too.
    pub fn create_project(&self, folder: &str, hosts: Vec<String>) -> Result<(), EngineError> {
        let folder = Path::new(folder);
        Project::create(folder).map_err(failed)?;
        if hosts.is_empty() {
            return Ok(());
        }
        let mut project = Project::load(folder).map_err(failed)?;
        project.read_hosts(&hosts);
        project.save(folder).map_err(failed)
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

    /// Reaches the servers through the proxy of a company, written `host:port`, or directly
    /// with none.
    pub fn set_company_proxy(&self, address: Option<String>) -> Result<(), EngineError> {
        let address = address.filter(|address| !address.trim().is_empty());
        let company: Option<CompanyProxy> =
            address.map(|it| it.parse()).transpose().map_err(failed)?;
        if let Some(devices) = lock(&self.devices).as_mut() {
            devices.set_company_proxy(company.is_some());
        }
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_company_proxy(company);
        }
        Ok(())
    }

    /// Moves the proxy to another port and returns it. Disconnect the devices first: they
    /// point at the old one.
    pub fn set_port(&self, port: u16) -> Result<u16, EngineError> {
        let port = {
            let mut proxy = lock(&self.proxy);
            let proxy = proxy
                .as_mut()
                .ok_or_else(|| failed("the proxy is not running"))?;
            self.runtime.block_on(proxy.move_to(port)).map_err(failed)?
        };
        if let Some(devices) = lock(&self.devices).as_mut() {
            devices.set_port(port);
        }
        // A device allowed before finds the proxy again.
        let _ = self.follow_network();
        Ok(port)
    }

    /// Speaks HTTP/2 where it can, or HTTP/1.1 only.
    pub fn set_http2(&self, on: bool) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_http2(on);
        }
    }

    /// How many exchanges are remembered.
    pub fn set_kept(&self, count: u32) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_kept(count as usize);
        }
    }

    /// Points this Mac at the proxy, until [`Engine::disconnect`].
    pub fn use_mac_proxy(&self) -> Result<(), EngineError> {
        self.with_devices(Devices::use_system_proxy).map(|_| ())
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

    /// Leaves `host` alone, not decrypted, on the connections made from now on: what is left to
    /// do for an app that accepts only the server's own certificate.
    pub fn pass_through_host(&self, host: String) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_host(&host, HostAction::PassThrough);
        }
    }

    /// Holds the requests to `path`, whatever their query, before the server or with their
    /// answer ready, or stops holding them.
    pub fn set_breakpoint(
        &self,
        method: String,
        host: String,
        path: String,
        at_response: bool,
        on: bool,
    ) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            let side = if at_response {
                Side::Response
            } else {
                Side::Request
            };
            let breakpoint = Breakpoint {
                method,
                host,
                path,
                side,
            };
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

    /// Forgets what was said in the exchange `id`.
    pub fn forget(&self, id: u64) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.forget(id);
        }
    }

    /// Sends the request of the exchange `id` again. It shows in the traffic as any other.
    pub fn repeat_request(&self, id: u64) -> Result<(), EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        self.runtime.spawn(proxy.repeat(id).map_err(failed)?);
        Ok(())
    }

    /// Forgets what was said in every exchange.
    pub fn clear_details(&self) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.clear_records();
        }
    }

    /// What answers the next call like the exchange `id`, with `scenario` on. `None` with no
    /// project, or when the exchange is not remembered.
    pub fn next_time(&self, id: u64, scenario: Option<String>) -> Option<NextTime> {
        let proxy = lock(&self.proxy);
        Some(proxy.as_ref()?.next(id, scenario.as_deref())?.into())
    }

    /// Chooses who answers calls like the exchange `id`, and writes it in the project.
    pub fn choose_answer(&self, id: u64, answer: NextAnswer) -> Result<(), EngineError> {
        self.change_for(id, |record, project| project.choose(record, &answer.into()))
    }

    /// The delay of calls like the exchange `id`, written in the project.
    pub fn set_delay(&self, id: u64, delay_ms: u64) -> Result<(), EngineError> {
        self.change_for(id, |record, project| project.delay(record, delay_ms))
    }

    /// Copies the response of the exchange `id` into a mock of the project, with its secrets
    /// hidden, and makes it the answer of the next calls.
    pub fn mock_response(
        &self,
        id: u64,
        name: &str,
        of_server: bool,
    ) -> Result<MockRef, EngineError> {
        self.change_for(id, |record, project| {
            let (endpoint, mock) = project.mock_of(record, name, of_server)?;
            project.choose(record, &Answer::Mock(mock.clone()))?;
            Ok(MockRef { endpoint, mock })
        })
    }

    /// A mock of the open project, to edit.
    pub fn mock(&self, mock: MockRef) -> Option<MockDetails> {
        let endpoint = lock(&self.proxy).as_ref()?.endpoint(&mock.endpoint)?;
        Some(MockDetails::of(&endpoint, endpoint.mock(&mock.mock)?))
    }

    /// Writes what was edited of a mock.
    pub fn change_mock(&self, endpoint: &str, changed: MockDetails) -> Result<(), EngineError> {
        self.edit(|project| {
            let mock = project.endpoints.get(endpoint);
            let mock = mock.and_then(|endpoint| endpoint.mock(&changed.id));
            let mock = mock.ok_or(Unusable::Gone)?;
            let once = changed.once;
            let mock = changed.applied_to(mock);
            let id = mock.id.clone();
            project.change_mock(endpoint, mock)?;
            project.set_once(endpoint, &id, once)
        })
    }

    /// Sends a held request to the server. `false` when the app is no longer waiting.
    pub fn continue_request(&self, id: u64) -> bool {
        self.decide(id, Decision::Continue)
    }

    /// Sends a held request to the server with what was changed. `false` when the app is no
    /// longer waiting.
    pub fn change_request(&self, id: u64, changes: RequestChanges) -> bool {
        self.decide(id, Decision::Change(Box::new(changes.into())))
    }

    /// Delivers a held answer with what was changed. `false` when the app is no longer waiting.
    pub fn change_response(&self, id: u64, changes: ResponseChanges) -> bool {
        self.decide(id, Decision::Change(Box::new(changes.into())))
    }

    /// Answers a held request with a response picked at its popup. `false` when the app is no
    /// longer waiting, or the mock is gone.
    pub fn answer_with(&self, id: u64, answer: HeldAnswer) -> bool {
        let mock = answer.mock(|mock| {
            let endpoint = lock(&self.proxy).as_ref()?.endpoint(&mock.endpoint)?;
            endpoint.mock(&mock.mock).cloned()
        });
        mock.is_some_and(|mock| self.decide(id, Decision::Mock(Box::new(mock))))
    }

    /// Picks the response of the next call like the exchange `id`, which the app gave up on.
    /// `false` when the exchange or the mock is gone.
    pub fn answer_next(&self, id: u64, answer: HeldAnswer) -> bool {
        let mock = answer.mock(|mock| {
            let endpoint = lock(&self.proxy).as_ref()?.endpoint(&mock.endpoint)?;
            endpoint.mock(&mock.mock).cloned()
        });
        let proxy = lock(&self.proxy);
        mock.is_some_and(|mock| {
            proxy
                .as_ref()
                .is_some_and(|proxy| proxy.answer_next(id, mock))
        })
    }

    /// The app gets a network error. `false` when it is no longer waiting.
    pub fn abort_request(&self, id: u64) -> bool {
        self.decide(id, Decision::Abort)
    }

    /// Keeps what was typed at the popup of the exchange `id` as a mock of the project. What
    /// answers the next calls stays.
    pub fn save_mock(
        &self,
        id: u64,
        name: String,
        status: u16,
        headers: Vec<NameValue>,
        body: String,
    ) -> Result<MockRef, EngineError> {
        let mock = popup::typed(name, status, headers, body);
        self.change_for(id, |record, project| {
            let (endpoint, mock) = project.add_mock(record, mock)?;
            Ok(MockRef { endpoint, mock })
        })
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
    /// Changes the open project out of what was said in the exchange `id`.
    /// Changes the open project and writes it.
    fn edit<T>(
        &self,
        change: impl FnOnce(&mut Project) -> Result<T, Unusable>,
    ) -> Result<T, EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        proxy.change_project(change).map_err(failed)
    }

    fn change_for<T>(
        &self,
        id: u64,
        change: impl FnOnce(&Record, &mut Project) -> Result<T, Unusable>,
    ) -> Result<T, EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let record = proxy
            .record(id)
            .ok_or_else(|| failed("the request is no longer kept"))?;
        proxy
            .change_project(|project| change(&record, project))
            .map_err(failed)
    }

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
    use crate::endpoints::{NewContent, NewResponse, RespondMode, SequenceStep, Share, path_match};
    use mockeca_core::secrets::InMemory;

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

    /// Asks the proxy of `engine` for a path of a server that is never reached.
    fn ask(port: u16, path: &str) -> String {
        use std::io::{Read, Write};

        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = format!(
            "GET http://api.example.com{path} HTTP/1.1\r\nHost: api.example.com\r\n\
             Connection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn a_response_is_made_a_mock_and_edited_through_the_bridge() {
        let folder = std::env::temp_dir().join(format!("mockeca-bridge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        // With no mock, the proxy answers by itself: nothing leaves this machine.
        let settings = r#"{"version": 1, "unmatched": {"policy": "error", "status": 503}}"#;
        std::fs::write(folder.join("project.json"), settings).unwrap();

        // A proxy with an authority of its own, and not the one of the Keychain.
        let engine = Engine::new().unwrap();
        let (sender, _events) = mpsc::unbounded_channel();
        let mut hosts = HostPolicy::default();
        hosts.set("api.example.com", HostAction::Read);
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            hosts,
            authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
            extra_roots: Vec::new(),
        };
        let proxy = engine
            .runtime
            .block_on(proxy::start(config, sender))
            .unwrap();
        let port = proxy.address().port();
        proxy.set_project(Project::load(&folder).unwrap(), folder.clone());
        *lock(&engine.proxy) = Some(proxy);

        assert!(ask(port, "/v1/orders").starts_with("HTTP/1.1 503"));
        let next = engine.next_time(1, None).unwrap();
        assert_eq!(next.answer, NextAnswer::Unmatched);

        let made = engine.mock_response(1, "Copy", false).unwrap();
        let mut mock = engine.mock(made.clone()).unwrap();
        assert_eq!((mock.status, mock.once), (503, false));

        mock.status = 200;
        mock.body = Some(r#"{"total": 2}"#.to_owned());
        engine.change_mock(&made.endpoint, mock.clone()).unwrap();
        engine.set_delay(1, 5).unwrap();
        assert_eq!(engine.mock(made.clone()).unwrap(), mock);
        let answer = ask(port, "/v1/orders");
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.ends_with(r#"{"total": 2}"#), "{answer}");

        engine.choose_answer(1, NextAnswer::Unmatched).unwrap();
        assert!(ask(port, "/v1/orders").starts_with("HTTP/1.1 503"));
        let next = engine.next_time(1, None).unwrap();
        assert_eq!((next.delay_ms, next.mocks.len()), (5, 1));

        engine.repeat_request(1).unwrap();
        engine.forget(1);
        assert!(engine.details(1).is_none());
        assert!(engine.repeat_request(1).is_err());

        // What is gone is an error, and not a silent change.
        assert!(engine.choose_answer(99, NextAnswer::Real).is_err());
        mock.id = "gone".to_owned();
        assert!(engine.change_mock(&made.endpoint, mock).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_held_request_is_answered_with_what_the_popup_picks() {
        let folder = std::env::temp_dir().join(format!("mockeca-popup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let settings = r#"{"version": 1, "unmatched": {"policy": "error", "status": 503}}"#;
        std::fs::write(folder.join("project.json"), settings).unwrap();

        let engine = Engine::new().unwrap();
        let (sender, mut events) = mpsc::unbounded_channel();
        let mut hosts = HostPolicy::default();
        hosts.set("api.example.com", HostAction::Read);
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            hosts,
            authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
            extra_roots: Vec::new(),
        };
        let proxy = engine
            .runtime
            .block_on(proxy::start(config, sender))
            .unwrap();
        let port = proxy.address().port();
        proxy.set_project(Project::load(&folder).unwrap(), folder.clone());
        *lock(&engine.proxy) = Some(proxy);
        engine.set_breakpoint(
            "GET".to_owned(),
            "api.example.com".to_owned(),
            "/v1/orders".to_owned(),
            false,
            true,
        );

        // Sends the request, decides on it once it is held, and returns what the app got.
        let mut decide = |decision: &dyn Fn(u64)| {
            let app = std::thread::spawn(move || ask(port, "/v1/orders"));
            let id = loop {
                if let Some(Event::Held { id, .. }) = engine.runtime.block_on(events.recv()) {
                    break id;
                }
            };
            decision(id);
            app.join().unwrap()
        };

        let typed = decide(&|id| {
            let answer = HeldAnswer::Typed {
                status: 418,
                headers: Vec::new(),
                body: r#"{"typed": true}"#.to_owned(),
            };
            assert!(engine.answer_with(id, answer));
        });
        assert!(typed.starts_with("HTTP/1.1 418"), "{typed}");
        assert!(typed.ends_with(r#"{"typed": true}"#), "{typed}");

        let broken = decide(&|id| assert!(engine.answer_with(id, HeldAnswer::ServerError)));
        assert!(broken.starts_with("HTTP/1.1 500"), "{broken}");

        // Kept from the popup, and then picked again with one edit, for this time only.
        let mock = engine
            .save_mock(1, "Kept".to_owned(), 201, Vec::new(), "{}".to_owned())
            .unwrap();
        let mut edited = engine.mock(mock.clone()).unwrap();
        edited.status = 202;
        let saved = decide(&|id| {
            let answer = HeldAnswer::Mock {
                mock: mock.clone(),
                edited: Some(edited.clone()),
            };
            assert!(engine.answer_with(id, answer));
        });
        assert!(saved.starts_with("HTTP/1.1 202"), "{saved}");
        assert_eq!(engine.mock(mock.clone()).unwrap().status, 201);

        let changed = decide(&|id| {
            let changes = RequestChanges {
                target: Some("/v1/orders?page=2".to_owned()),
                ..RequestChanges::default()
            };
            assert!(engine.change_request(id, changes));
        });
        assert!(changed.starts_with("HTTP/1.1 503"), "{changed}");

        let dropped = decide(&|id| {
            let mut gone = mock.clone();
            gone.mock = "gone".to_owned();
            let answer = HeldAnswer::Mock {
                mock: gone,
                edited: None,
            };
            assert!(!engine.answer_with(id, answer), "it is still held");
            assert!(engine.answer_with(id, HeldAnswer::NoConnection));
        });
        assert_eq!(dropped, "");

        assert_eq!(decide(&|id| assert!(engine.abort_request(id))), "");
        assert!(!engine.abort_request(999));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_project_is_made_with_its_hosts_and_listed_without_opening_it() {
        let folder = std::env::temp_dir().join(format!("mockeca-card-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.to_string_lossy().into_owned();
        assert_eq!(project_card(&path), None);

        let engine = Engine::new().unwrap();
        let hosts = vec![
            " api.example.com ".to_owned(),
            String::new(),
            "*.example.org".to_owned(),
        ];
        engine.create_project(&path, hosts.clone()).unwrap();
        // Asking again adds nothing twice.
        engine.create_project(&path, hosts).unwrap();

        let card = project_card(&path).unwrap();
        assert_eq!(card.hosts, ["api.example.com", "*.example.org"]);
        assert_eq!((card.endpoints, card.rules), (0, 0));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn rules_are_written_to_the_project_and_keep_their_order() {
        let folder = std::env::temp_dir().join(format!("mockeca-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let engine = Engine::new().unwrap();
        let (sender, _events) = mpsc::unbounded_channel();
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            hosts: HostPolicy::default(),
            authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
            extra_roots: Vec::new(),
        };
        let proxy = engine
            .runtime
            .block_on(proxy::start(config, sender))
            .unwrap();
        *lock(&engine.proxy) = Some(proxy);
        engine
            .create_project(&folder.to_string_lossy(), Vec::new())
            .unwrap();
        lock(&engine.proxy)
            .as_ref()
            .unwrap()
            .set_project(Project::load(&folder).unwrap(), folder.clone());

        let first = engine.create_rule("One").unwrap();
        let second = engine.create_rule("Two").unwrap();
        let mut rule = engine.rules().remove(1);
        rule.enabled = true;
        rule.path = "/v1/*".to_owned();
        rule.conditions[0].starts_group = false;
        rule.conditions[0].comparison = rules::RuleOp::Exists;
        rule.actions.push(rules::RuleAction::Wait { seconds: 2 });
        engine.change_rule(rule.clone()).unwrap();
        engine.move_rule(&second, 0).unwrap();

        // A value that an operator does not take is not kept.
        rule.conditions[0].value = String::new();
        let written = Project::load(&folder).unwrap();
        assert_eq!(written.rules.len(), 2);
        assert_eq!(engine.rules()[0], rule);

        // What cannot be written is refused, and the file stays as it was.
        let mut broken = rule.clone();
        broken.conditions[0].field = rules::RuleField::RequestHeader;
        assert!(engine.change_rule(broken).is_err());
        assert_eq!(Project::load(&folder).unwrap(), written);

        assert_eq!(engine.try_rule(rule, 99), None);
        engine.remove_rule(&first).unwrap();
        assert_eq!(engine.rules().len(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_scenario_that_is_on_stays_on_when_it_is_renamed() {
        let folder = std::env::temp_dir().join(format!("mockeca-scenarios-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let engine = Engine::new().unwrap();
        let (sender, _events) = mpsc::unbounded_channel();
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            hosts: HostPolicy::default(),
            authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
            extra_roots: Vec::new(),
        };
        let proxy = engine
            .runtime
            .block_on(proxy::start(config, sender))
            .unwrap();
        *lock(&engine.proxy) = Some(proxy);
        engine
            .create_project(&folder.to_string_lossy(), Vec::new())
            .unwrap();
        lock(&engine.proxy)
            .as_ref()
            .unwrap()
            .set_project(Project::load(&folder).unwrap(), folder.clone());

        let name = engine.create_scenario("Offline").unwrap();
        assert!(engine.set_scenario(Some(name.clone())));
        let mut scenario = engine.scenarios().remove(0);
        scenario.name = "Down".to_owned();
        scenario.rules = scenarios::ScenarioRules::Off;
        scenario.unmatched = UnmatchedPolicy::Drop;
        engine.change_scenario(&name, scenario.clone()).unwrap();

        // The policy of the scenario that is on is the one in force.
        assert_eq!(engine.summary().unmatched, UnmatchedPolicy::Drop);
        assert_eq!(engine.scenarios(), [scenario]);
        let copy = engine.duplicate_scenario("Down", "Down (copy)").unwrap();
        engine.remove_scenario(&copy).unwrap();
        engine.remove_scenario("Down").unwrap();
        assert!(Project::load(&folder).unwrap().scenarios.is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_response_of_the_server_is_saved_and_new_ones_are_written() {
        use std::io::{Read, Write};

        let folder = std::env::temp_dir().join(format!("mockeca-saved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);

        // A server on this computer, which answers one call.
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = server.local_addr().unwrap();
        let served = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut asked = [0; 1024];
            assert!(stream.read(&mut asked).unwrap() > 0);
            let body = r#"{"total": 1, "access_token": "secret"}"#;
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).unwrap();
        });

        let engine = Engine::new().unwrap();
        let (sender, _events) = mpsc::unbounded_channel();
        let mut hosts = HostPolicy::default();
        hosts.set("127.0.0.1", HostAction::Read);
        hosts.set("api.example.com", HostAction::Read);
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            hosts,
            authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
            extra_roots: Vec::new(),
        };
        let proxy = engine
            .runtime
            .block_on(proxy::start(config, sender))
            .unwrap();
        let port = proxy.address().port();
        *lock(&engine.proxy) = Some(proxy);
        engine
            .create_project(&folder.to_string_lossy(), Vec::new())
            .unwrap();
        lock(&engine.proxy)
            .as_ref()
            .unwrap()
            .set_project(Project::load(&folder).unwrap(), folder.clone());

        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = format!(
            "GET http://{address}/v1/orders HTTP/1.1\r\nHost: {address}\r\n\
             Connection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        served.join().unwrap();

        let saved = engine.save_recording(1).unwrap();
        assert!(engine.save_recording(99).is_err());
        let listed = engine.recordings(&saved.endpoint);
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].id.as_str(), listed[0].status),
            (saved.recording.as_str(), 200)
        );
        let details = engine.recording(saved.clone()).unwrap();
        assert!(details.request.starts_with("GET /v1/orders HTTP/1.1\n"));
        assert!(details.body.as_ref().unwrap().contains("(hidden)"));
        assert_eq!(engine.endpoints()[0].request.path, "/v1/orders");
        let copy = engine.mock_recording(saved.clone(), "Copy").unwrap();
        assert_eq!(engine.mock(copy).unwrap().body, details.body);
        engine.remove_recording(saved.clone()).unwrap();
        assert!(engine.recordings(&saved.endpoint).is_empty());
        assert!(engine.mock_recording(saved, "Copy").is_err());

        let response = NewResponse {
            name: "With reviews".to_owned(),
            status: 201,
            delay_ms: 0,
            headers: vec![NameValue {
                name: "content-type".to_owned(),
                value: "application/json".to_owned(),
            }],
            body: r#"{"store": "{{path.id}}"}"#.to_owned(),
            content: NewContent::Json,
        };
        let made = engine
            .create_endpoint("GET", "/v1/stores/:id", response.clone())
            .unwrap();
        let answer = ask(port, "/v1/stores/3");
        assert!(answer.starts_with("HTTP/1.1 201"), "{answer}");
        assert!(answer.ends_with(r#"{"store": "3"}"#), "{answer}");
        assert!(
            engine
                .create_endpoint("GET", "/v1/stores/:id", response.clone())
                .is_err()
        );

        let silent = NewResponse {
            content: NewContent::Timeout,
            ..response.clone()
        };
        let silent = engine
            .create_response(&made.endpoint, silent, false)
            .unwrap();
        assert_eq!(
            engine.mock(silent).unwrap().failure,
            Some(FailureKind::Timeout)
        );
        let second = NewResponse {
            name: "Second".to_owned(),
            ..response
        };
        let second = engine
            .create_response(&made.endpoint, second, true)
            .unwrap();
        let listed = engine.endpoints();
        let endpoint = listed.iter().find(|item| item.id == made.endpoint).unwrap();
        assert_eq!(endpoint.answer, NextAnswer::Mock { id: second.mock });

        assert_eq!(
            path_match("/v1/stores/:id", "/v1/stores/3?page=1"),
            Some(vec![NameValue {
                name: "id".to_owned(),
                value: "3".to_owned()
            }])
        );
        assert_eq!(path_match("/v1/stores/:id", "/v1/shops/3"), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_endpoints_of_the_open_project_are_listed_and_edited() {
        let folder = std::env::temp_dir().join(format!("mockeca-endpoints-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let engine = Engine::new().unwrap();
        assert_eq!(engine.endpoints(), []);

        let (sender, _events) = mpsc::unbounded_channel();
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            hosts: HostPolicy::default(),
            authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
            extra_roots: Vec::new(),
        };
        let proxy = engine
            .runtime
            .block_on(proxy::start(config, sender))
            .unwrap();
        *lock(&engine.proxy) = Some(proxy);

        engine
            .create_project(&folder.to_string_lossy(), Vec::new())
            .unwrap();
        std::fs::write(
            folder.join("endpoints/get-a.json"),
            r#"{"version":1,"method":"GET","path":"/a","match":{"by":"query","params":{"x":"1"}}}"#,
        )
        .unwrap();
        lock(&engine.proxy)
            .as_ref()
            .unwrap()
            .set_project(Project::load(&folder).unwrap(), folder.clone());

        let empty = NewResponse {
            name: "Empty list".to_owned(),
            status: 200,
            delay_ms: 0,
            headers: Vec::new(),
            body: "{}".to_owned(),
            content: NewContent::Json,
        };
        let mock = engine.create_response("get-a", empty, false).unwrap();
        assert_eq!(mock.mock, "empty-list");
        engine
            .answer_endpoint(
                "get-a",
                NextAnswer::Mock {
                    id: mock.mock.clone(),
                },
            )
            .unwrap();
        let mut request = engine.endpoints()[0].request.clone();
        "/b".clone_into(&mut request.path);
        request.stops_response = true;
        engine.change_endpoint("get-a", request.clone()).unwrap();

        let listed = engine.endpoints();
        assert_eq!(listed[0].request, request);
        assert_eq!(listed[0].mocks[0].name, "Empty list");
        assert_eq!(listed[0].mocks[0].status, Some(200));

        // A path that cannot be one is refused, and nothing changes.
        "b".clone_into(&mut request.path);
        assert!(engine.change_endpoint("get-a", request).is_err());
        assert_eq!(engine.endpoints(), listed);

        let step = SequenceStep {
            answer: mock.mock.clone(),
            times: 2,
        };
        engine
            .set_sequence("get-a", vec![step.clone()], true)
            .unwrap();
        engine.restart_sequence("get-a");
        assert_eq!(
            engine.endpoints()[0].mode,
            RespondMode::Sequence {
                steps: vec![step],
                restarts: true
            }
        );
        let share = Share {
            answer: "real".to_owned(),
            percent: 40,
        };
        engine.set_random("get-a", vec![share.clone()]).unwrap();
        assert_eq!(
            engine.endpoints()[0].mode,
            RespondMode::Random {
                shares: vec![share]
            }
        );

        let source = folder.join("note.txt");
        std::fs::write(&source, "hello").unwrap();
        let content = NewContent::File {
            source: source.to_string_lossy().into_owned(),
            content_type: "text/plain".to_owned(),
        };
        engine.set_content(mock.clone(), content).unwrap();
        let details = engine.mock(mock.clone()).unwrap();
        assert_eq!(details.file.as_deref(), Some("files/note.txt"));
        engine
            .set_content(mock.clone(), NewContent::Timeout)
            .unwrap();
        let details = engine.mock(mock.clone()).unwrap();
        assert_eq!(details.failure, Some(FailureKind::Timeout));
        assert_eq!(engine.endpoints()[0].mocks[0].status, None);

        engine.answer_endpoint("get-a", NextAnswer::Real).unwrap();
        engine
            .answer_endpoint(
                "get-a",
                NextAnswer::Mock {
                    id: mock.mock.clone(),
                },
            )
            .unwrap();
        engine.remove_mock(mock).unwrap();
        assert_eq!(engine.endpoints()[0].answer, NextAnswer::Unmatched);
        engine.remove_endpoint("get-a").unwrap();
        assert_eq!(engine.endpoints(), []);
        assert!(!folder.join("endpoints/get-a.json").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_device_is_decided_about_only_after_it_asks() {
        let engine = Engine::new().unwrap();
        assert!(
            engine.decide_device("192.168.0.52", true).is_err(),
            "not running"
        );
        assert!(engine.forget_device("192.168.0.52").is_err(), "not running");
        assert!(engine.set_connecting_device(false).is_err(), "not running");
        assert_eq!(engine.known_devices(), []);

        let (sender, _events) = mpsc::unbounded_channel();
        let config = Config {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            hosts: HostPolicy::default(),
            authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
            extra_roots: Vec::new(),
        };
        let proxy = engine.runtime.block_on(proxy::start(config, sender));
        *lock(&engine.proxy) = Some(proxy.unwrap());

        // With no device being connected and none allowed, nothing is opened.
        assert_eq!(engine.set_connecting_device(false).unwrap(), None);
        assert!(engine.decide_device("here", true).is_err());
        assert!(
            engine.decide_device("192.168.0.52", true).is_err(),
            "never asked"
        );
        engine.forget_device("192.168.0.52").unwrap();
        assert_eq!(engine.known_devices(), []);
        assert_eq!(engine.stop(), [] as [String; 0]);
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
