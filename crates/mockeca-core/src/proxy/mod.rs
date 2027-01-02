//! Forwards HTTP and HTTPS, reading only the hosts the user chose, and answers them as the
//! project says.
//!
//! Built on `hudsucker` (`docs/decisions/0001-proxy.md`). The events keep what was captured as it
//! was: whoever saves, copies or prints them must mask it first (SPEC section 9).

mod certificates;
mod company;
mod connector;
mod gate;
mod handler;
mod live;
mod measured;
mod paced;
mod profiles;
mod refusals;
mod repeat;
mod setup;
#[cfg(test)]
mod tests;

pub use company::{BadAddress, CompanyProxy};
pub use profiles::{DeviceId, DeviceSettings, NetworkProfile};
pub use repeat::CannotRepeat;

use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use hudsucker::{
    Proxy,
    hyper::{Method, Uri},
    rustls::ClientConfig,
    rustls::crypto::aws_lc_rs,
    tokio_tungstenite::Connector as Websocket,
};
use rustls_pki_types::CertificateDer;
use rustls_platform_verifier::Verifier;
use tokio::{
    net::TcpListener,
    sync::{mpsc::UnboundedSender, oneshot},
    task::JoinHandle,
};

use crate::{
    approvals::{Approvals, KnownDevice},
    ca::CertificateAuthority,
    capture::{Captures, Direction, LiveKind, LiveMessage, Record},
    hosts::{HostAction, HostPolicy, normalized},
    lan::LocalNetwork,
    next::{Next, Unusable},
    project::{self, Endpoint, Mock, Project, ProjectError, Rule, Scenario, Unmatched},
    recordings::{self, Recording},
    rules::{self, Trial},
    session::{Session, Source, Summary},
};
use certificates::Certificates;
use connector::Connector;
use handler::Handler;
use profiles::Profiles;
use refusals::Ending;

/// How long [`RunningProxy::stop`] waits for open connections.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// How long closing the port of the network waits for them.
const CLOSE_WAIT: Duration = Duration::from_millis(100);

/// Where requests are held, before they go to the server or with the answer ready. The query
/// does not count.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Breakpoint {
    pub method: String,
    pub host: String,
    pub path: String,
    pub side: Side,
}

/// Why the project could not be changed.
#[derive(Debug, thiserror::Error)]
pub enum ChangeError {
    #[error("no project is open")]
    NoProject,
    #[error(transparent)]
    Unusable(#[from] Unusable),
    #[error(transparent)]
    Project(#[from] ProjectError),
}

/// What to do with a request that is held. What is answered here is final: neither a rule nor
/// a breakpoint touches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Let it go on: to the server, or to the app.
    Continue,
    /// Let it go on with what was changed.
    Change(Box<Changes>),
    /// Give the app this JSON, byte for byte.
    Answer { status: u16, body: String },
    /// Answer with this mock. One with no id was typed here, and is not of the project.
    Mock(Box<Mock>),
    /// The app gets a network error.
    Abort,
}

/// What was changed of a held request, or of the answer held for it. What is `None` goes as it
/// came, byte for byte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Of an answer only.
    pub status: Option<u16>,
    pub method: Option<String>,
    /// The path and the query.
    pub target: Option<String>,
    pub headers: Option<Vec<(String, String)>>,
    pub body: Option<String>,
    /// Whether to stop again with the answer ready. `None` leaves what the breakpoints say.
    pub stop_response: Option<bool>,
}

/// Where a request is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Before anything answers it.
    Request,
    /// After the answer is ready, before the app gets it.
    Response,
}

/// What asked to stop it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A breakpoint set with [`RunningProxy::set_breakpoint`].
    App,
    /// The endpoint, in the project.
    Project,
    /// The popup of the request, which asked to stop at this answer too.
    Popup,
    /// The unmatched policy.
    Unmatched,
    /// A rule.
    Rule,
    /// The choice of a scenario.
    Scenario,
}

/// Who answered, when it was not the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum By {
    /// A JSON given at a breakpoint.
    Popup,
    /// A mock of the project, by name.
    Mock(String),
    /// A rule that changed or dropped the answer, by name.
    Rule(String),
    /// A choice of a scenario that is not a mock, by the name of the scenario.
    Scenario(String),
    /// The unmatched policy.
    NoMock,
    /// The network profile of the device, which lost the request.
    Network(NetworkProfile),
}

/// What the app gets from the unmatched policy "return an error".
pub const NO_MOCK: &str = r#"{"error":"no_mock","message":"No mock for this endpoint."}"#;

/// A mock that no request has been answered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unused {
    /// The endpoint, by id.
    pub endpoint: String,
    pub method: String,
    pub path: String,
    /// The mock, by id.
    pub mock: String,
    pub name: String,
}

/// One line of the log: a step of what happened to a request (SPEC section 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The host is read.
    Host,
    /// The endpoint of the request, by id, when there is one.
    Endpoint(Option<String>),
    /// Whether it stops before being answered.
    RequestBreakpoint(bool),
    /// Which level chose who answers; none when the mocks are off.
    Choice(Option<Source>),
    /// The rule that acted, by id.
    Rule(Option<String>),
    /// It left for the server.
    Forwarded,
    /// The server answered, before any rule or breakpoint.
    Received {
        status: u16,
    },
    /// A mock of the project answers, by name.
    Mocked(String),
    /// What the rule of the step before did.
    Changed {
        status: Option<u16>,
        body: bool,
        wait_ms: u64,
        dropped: bool,
    },
    /// Whether it stops with the answer ready.
    ResponseBreakpoint(bool),
    Delivered {
        delay_ms: u64,
    },
}

pub struct Config {
    pub listen: SocketAddr,
    pub hosts: HostPolicy,
    pub authority: CertificateAuthority,
    /// Certificates to trust when calling a server, besides those the system trusts.
    pub extra_roots: Vec<CertificateDer<'static>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A request to a host that is read.
    Request {
        id: u64,
        method: String,
        scheme: String,
        host: String,
        port: Option<u16>,
        /// Path and query.
        target: String,
        /// The port of this Mac it arrived at: that of [`RunningProxy::address`], or one of
        /// [`RunningProxy::listen`].
        via: u16,
        /// The address of the device that sent it, when it is not this Mac.
        from: Option<IpAddr>,
        at: SystemTime,
    },
    /// The app has the whole answer of a request.
    Done {
        id: u64,
        /// Since the request arrived, with any delay and any time it was held.
        duration: Duration,
        /// Bytes of the body, as they went: compressed when the answer was.
        size: u64,
        content_type: Option<String>,
    },
    Response {
        id: u64,
        status: u16,
    },
    /// The request stopped at a breakpoint and waits for [`RunningProxy::decide`].
    Held {
        id: u64,
        side: Side,
        origin: Origin,
    },
    /// The app closed the connection while the request was held.
    GaveUp {
        id: u64,
    },
    /// The app got an answer that is not the server's.
    Answered {
        id: u64,
        status: u16,
        by: By,
    },
    /// The connection was closed with no answer, on purpose.
    Dropped {
        id: u64,
        by: By,
    },
    /// The request is kept and will never be answered, on purpose. `GaveUp` follows when the
    /// app stops waiting.
    Stalled {
        id: u64,
        by: By,
    },
    Log {
        id: u64,
        step: Step,
        /// Since the request arrived.
        after: Duration,
    },
    /// The server could not be reached. The app received a 502.
    Failed {
        id: u64,
        reason: String,
    },
    /// A host that is not read. Nothing else is known about the traffic.
    PassedThrough {
        host: String,
        /// The user listed it as pass through, so there is nothing to offer.
        listed: bool,
    },
    Blocked {
        host: String,
    },
    /// A device of the network that the user did not decide about tried to use the proxy. Said
    /// again when more is known of what it is.
    DeviceAsks {
        address: IpAddr,
        name: String,
    },
    /// A device of the network was allowed without asking, as every one is.
    DeviceJoined {
        address: IpAddr,
        name: String,
    },
    /// A WebSocket or a stream of events is open, under the id of the request that asked for
    /// it. Its messages follow.
    Opened {
        id: u64,
        kind: LiveKind,
        host: String,
        /// Path and query.
        target: String,
    },
    /// A message went through a connection that stays open.
    Message {
        id: u64,
        /// From 1; [`RunningProxy::message`] has the whole message.
        seq: u64,
        direction: Direction,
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
    /// The app will never get this held message.
    Discarded {
        id: u64,
        seq: u64,
    },
    Closed {
        id: u64,
    },
    /// An app did not accept the certificate it was shown for a host: it pins the server's, or
    /// its device does not trust ours.
    Refused {
        host: String,
        /// The address of the device, when it is not this Mac.
        from: Option<IpAddr>,
        /// The port of this Mac it arrived at.
        via: u16,
        /// Whether the same device accepted the certificate for another request, which says
        /// that it is the app that pins.
        trusted: bool,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    #[error("could not listen: {0}")]
    Listen(#[from] std::io::Error),
    #[error("could not set up TLS: {0}")]
    Tls(#[from] hudsucker::rustls::Error),
    #[error("could not start the proxy: {0}")]
    Start(#[from] hudsucker::Error),
}

pub struct RunningProxy {
    address: SocketAddr,
    shared: Arc<Shared>,
    server: Server,
    listening: Vec<Listening>,
    /// The port open to the local network, and the address it is on.
    network: Option<(IpAddr, Listening)>,
}

/// What a port of the proxy is made of, to open another.
struct Server {
    certificates: Certificates,
    connector: Connector,
    upstream: Arc<ClientConfig>,
}

/// One port, and what stops it.
struct Listening {
    stop: oneshot::Sender<()>,
    task: JoinHandle<Result<(), hudsucker::Error>>,
}

impl RunningProxy {
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// What was said in the exchange `id`, as far as it went. `None` when it is not
    /// remembered.
    pub fn record(&self, id: u64) -> Option<Record> {
        self.shared.captures().get(id).cloned()
    }

    /// What `rule` would do with the exchange `id`. `None` when it has no answer, or is not
    /// remembered.
    pub fn try_rule(&self, rule: &Rule, id: u64) -> Option<Trial> {
        rules::try_on(rule, &self.record(id)?)
    }

    /// The rules of the open project, in the order they are tried.
    pub fn rules(&self) -> Vec<Rule> {
        self.shared.session().project().rules.clone()
    }

    /// Forgets what was said in the exchange `id`.
    pub fn forget(&self, id: u64) {
        self.shared.captures().remove(id);
    }

    /// One message of a connection that stays open, while it is kept.
    pub fn message(&self, id: u64, seq: u64) -> Option<LiveMessage> {
        self.shared.captures().get(id)?.messages.get(seq).cloned()
    }

    /// Sends the request of the exchange `id` again. The returned future does it, and ends when
    /// the answer is all there: spawn it.
    pub fn repeat(&self, id: u64) -> Result<impl Future<Output = ()> + use<>, CannotRepeat> {
        let request = repeat::request(&self.record(id).ok_or(CannotRepeat::Gone)?)?;
        let address = self.address;
        Ok(async move {
            // A failure is also told by the events: a dropped connection is what a mock may do.
            let _ = repeat::send(address, request).await;
        })
    }

    /// The request of the exchange `id` as a `curl` command, with its secrets hidden.
    pub fn curl(&self, id: u64) -> Option<String> {
        let mask = self.shared.session().mask();
        Some(self.record(id)?.curl(&mask))
    }

    /// An endpoint of the open project.
    pub fn endpoint(&self, id: &str) -> Option<Endpoint> {
        self.shared.session().endpoint(id).cloned()
    }

    /// What answers the next call like the exchange `id`, with `scenario` on. `None` with no
    /// project, or when the exchange is not remembered.
    pub fn next(&self, id: u64, scenario: Option<&str>) -> Option<Next> {
        self.shared.folder().as_ref()?;
        let record = self.record(id)?;
        self.shared.session().next(&record, scenario).ok()
    }

    /// The endpoints of the open project, by their ids, in its order.
    pub fn endpoints(&self) -> Vec<(String, Endpoint)> {
        let session = self.shared.session();
        let endpoints = session.project().endpoints.iter();
        endpoints
            .map(|(id, endpoint)| (id.clone(), endpoint.clone()))
            .collect()
    }

    /// Saves what the server sent in the exchange `id`, with its secrets hidden, and returns
    /// the ids of the endpoint and of the recording. The endpoint is added when the project
    /// has none.
    pub fn save_recording(&self, id: u64) -> Result<(String, String), ChangeError> {
        let folder = self.shared.folder().clone();
        let folder = folder.ok_or(ChangeError::NoProject)?;
        let record = self.record(id).ok_or(Unusable::Gone)?;
        let mut session = self.shared.session();
        // First what cannot be saved at all, so that no endpoint is added for nothing.
        let recording = Recording::of(&record, &session.mask())?;
        let mut project = session.project().clone();
        let endpoint = project.endpoint_for(&record)?;
        // Replacing the project when nothing changed would not do harm, but saving often must
        // not start the sequences over.
        if project != *session.project() {
            project.save_changes(session.project(), &folder)?;
            session.replace(project);
        }
        let saved = recordings::save(&folder, &endpoint, &recording)?;
        Ok((endpoint, saved))
    }

    /// The recordings of an endpoint and their ids, the newest first.
    pub fn recordings(&self, endpoint: &str) -> Vec<(String, Recording)> {
        let folder = self.shared.folder().clone();
        folder.map_or_else(Vec::new, |folder| recordings::list(&folder, endpoint))
    }

    pub fn recording(&self, endpoint: &str, id: &str) -> Option<Recording> {
        let folder = self.shared.folder().clone()?;
        recordings::read(&folder, endpoint, id)
    }

    pub fn remove_recording(&self, endpoint: &str, id: &str) -> Result<(), ChangeError> {
        let folder = self.shared.folder().clone();
        let folder = folder.ok_or(ChangeError::NoProject)?;
        Ok(recordings::remove(&folder, endpoint, id)?)
    }

    /// Copies a file into the open project, for a response to send it.
    pub fn add_file(&self, source: &Path) -> Result<String, ChangeError> {
        let folder = self.shared.folder().clone();
        let folder = folder.ok_or(ChangeError::NoProject)?;
        Ok(project::add_file(&folder, source)?)
    }

    /// The next call to an endpoint with a sequence is its first step again.
    pub fn restart_sequence(&self, endpoint: &str) {
        self.shared.session().restart_sequence(endpoint);
    }

    /// Changes the open project, writes the files that changed and uses it from now on.
    /// Reads the open project as it is now.
    pub fn read_project<T>(&self, read: impl FnOnce(&Project) -> T) -> Result<T, ChangeError> {
        if self.shared.folder().is_none() {
            return Err(ChangeError::NoProject);
        }
        Ok(read(self.shared.session().project()))
    }

    /// A copy of the open project and its folder, so that a long reading holds nothing up.
    pub fn open_project(&self) -> Result<(Project, PathBuf), ChangeError> {
        let folder = self.shared.folder().clone();
        let folder = folder.ok_or(ChangeError::NoProject)?;
        Ok((self.shared.session().project().clone(), folder))
    }

    pub fn change_project<T>(
        &self,
        change: impl FnOnce(&mut Project) -> Result<T, Unusable>,
    ) -> Result<T, ChangeError> {
        let folder = self.shared.folder().clone();
        let folder = folder.ok_or(ChangeError::NoProject)?;
        let mut session = self.shared.session();
        let mut project = session.project().clone();
        let done = change(&mut project)?;
        project.save_changes(session.project(), &folder)?;
        session.replace(project);
        Ok(done)
    }

    /// Forgets what was said in every exchange.
    pub fn clear_records(&self) {
        self.shared.captures().clear();
    }

    /// Lists a host. It applies to the connections made from now on, over what the project
    /// lists.
    pub fn set_host(&self, pattern: &str, action: HostAction) {
        self.shared
            .hosts()
            .change(|hosts| hosts.chosen.push((pattern.to_owned(), action)));
    }

    /// Every listed host, with what happens to it and why it is listed.
    pub fn host_rules(&self) -> Vec<HostRule> {
        self.shared.hosts().rules()
    }

    /// What the user listed in this app, in place of what was chosen before, and the hosts
    /// they took off the list Mockeca starts with.
    pub fn set_user_hosts(&self, chosen: Vec<(String, HostAction)>, without: Vec<String>) {
        self.shared.hosts().change(|hosts| {
            hosts.chosen = chosen;
            hosts.without = without;
        });
    }

    /// Lists a host in the open project, or stops listing it with no action, and writes it.
    pub fn set_project_host(
        &self,
        pattern: &str,
        action: Option<HostAction>,
    ) -> Result<(), ChangeError> {
        self.change_project(|project| {
            project.set_host(pattern, action);
            Ok(())
        })?;
        let listed = self.shared.session().project().settings.hosts.clone();
        let listed = listed.into_iter().map(|host| (host.pattern, host.action));
        let wanted = normalized(pattern);
        self.shared.hosts().change(|hosts| {
            hosts.of_project = listed.collect();
            // What was chosen for it in this run would win over the project.
            hosts
                .chosen
                .retain(|(chosen, _)| normalized(chosen) != wanted);
        });
        Ok(())
    }

    /// Uses this project from now on. Its files, for file mocks, are in `folder`.
    pub fn set_project(&self, project: Project, folder: PathBuf) {
        let listed = project.settings.hosts.clone();
        let listed = listed.into_iter().map(|host| (host.pattern, host.action));
        self.shared
            .hosts()
            .change(|hosts| hosts.of_project = listed.collect());
        *self.shared.folder() = Some(folder);
        self.shared.session().replace(project);
    }

    /// Stops using a project: everything goes to the server again.
    pub fn close_project(&self) {
        self.shared.hosts().change(|hosts| hosts.of_project.clear());
        *self.shared.folder() = None;
        *self.shared.session() = Session::default();
        *self.shared.active() = None;
        for own in self.shared.profiles().scenarios() {
            *own = None;
        }
    }

    /// The scenarios of the open project, in its order.
    pub fn scenarios(&self) -> Vec<Scenario> {
        self.shared.session().project().scenarios.clone()
    }

    /// Changes a scenario and writes it. One that is on stays on under its new name.
    pub fn change_scenario(&self, name: &str, changed: Scenario) -> Result<(), ChangeError> {
        let renamed = changed.name.trim().to_owned();
        self.change_project(|project| project.set_scenario(name, changed))?;
        let rename = |on: &mut Option<String>| {
            if on.as_deref() == Some(name) {
                *on = Some(renamed.clone());
            }
        };
        rename(&mut self.shared.active());
        self.shared.profiles().scenarios().for_each(rename);
        Ok(())
    }

    /// Makes a scenario of the project the active one, or none. `false` when there is no such
    /// scenario, and then nothing changes.
    pub fn set_scenario(&self, name: Option<&str>) -> bool {
        let known = self.shared.knows(name);
        if known {
            *self.shared.active() = name.map(str::to_owned);
        }
        known
    }

    /// Sets what a device has of its own. `false` when the project has no scenario of that
    /// name, and then nothing changes.
    pub fn set_device(&self, device: DeviceId, settings: DeviceSettings) -> bool {
        let known = self.shared.knows(settings.scenario.as_deref());
        if known {
            let network = settings.network;
            self.shared.profiles().set(device, settings);
            self.shared.cut_if_offline(device, network);
        }
        known
    }

    /// What a device has of its own.
    pub fn device_settings(&self, device: DeviceId) -> DeviceSettings {
        self.shared.profiles().settings(device)
    }

    /// The mocks of the project that no request has been answered with.
    pub fn unused_mocks(&self) -> Vec<Unused> {
        let session = self.shared.session();
        let unused = session.unused().map(|(id, endpoint, mock)| Unused {
            endpoint: id.clone(),
            method: endpoint.method.clone(),
            path: endpoint.path.clone(),
            mock: mock.id.clone(),
            name: mock.name.clone(),
        });
        unused.collect()
    }

    /// Changes what happens to a request with no mock. The open project keeps the choice in
    /// its file; when that cannot be written, nothing changes.
    pub fn set_unmatched(&self, unmatched: Unmatched) -> Result<(), ProjectError> {
        let folder = self.shared.folder().clone();
        if let Some(folder) = folder {
            project::set_unmatched(&folder, unmatched.clone())?;
        }
        self.shared.session().set_unmatched(unmatched);
        Ok(())
    }

    /// What the project in use holds, with the active scenario applied.
    pub fn summary(&self) -> Summary {
        let active = self.shared.active().clone();
        self.shared.session().summary(active.as_deref())
    }

    /// With the mocks off, mocks, scenarios, rules and the unmatched policy are skipped and
    /// everything goes to the server. Breakpoints still work.
    pub fn set_mocks_active(&self, active: bool) {
        self.shared.mocks.store(active, Ordering::Relaxed);
    }

    /// With the breakpoints off, nothing stops.
    pub fn set_breakpoints_active(&self, active: bool) {
        self.shared.stopping.store(active, Ordering::Relaxed);
    }

    /// Reaches the servers through the proxy of a company, or directly with `None`. It
    /// applies to the connections made from now on.
    pub fn set_company_proxy(&self, proxy: Option<CompanyProxy>) {
        self.shared.company.set(proxy);
    }

    /// While paused, traffic goes straight to the server: it is not read, reported, mocked or
    /// stopped.
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    /// Adds or removes a breakpoint. It applies to the requests made from now on.
    /// Picks the response of the next call like the exchange `id`, for that call only. It is
    /// not stopped before the server, since it is already decided. `false` when the exchange is
    /// not remembered.
    pub fn answer_next(&self, id: u64, mock: Mock) -> bool {
        let Some(record) = self.record(id) else {
            return false;
        };
        let Ok(uri) = record.url.parse::<Uri>() else {
            return false;
        };
        let Some(host) = uri.host() else {
            return false;
        };
        let call = Breakpoint {
            side: Side::Request,
            method: record.method.to_string(),
            host: host.to_owned(),
            path: uri.path().to_owned(),
        };
        self.shared.one_shots().insert(call, mock);
        true
    }

    pub fn set_breakpoint(&self, breakpoint: Breakpoint, on: bool) {
        let breakpoints = &self.shared.breakpoints;
        let mut breakpoints = breakpoints.write().unwrap_or_else(PoisonError::into_inner);
        if on {
            breakpoints.insert(breakpoint);
        } else {
            breakpoints.remove(&breakpoint);
        }
    }

    /// Lets a held request go. `false` when it is no longer waiting.
    pub fn decide(&self, id: u64, decision: Decision) -> bool {
        // Taken out first, so that it is not reported as given up as well.
        let Some(waiting) = self.shared.held().remove(&id) else {
            return false;
        };
        let delivered = waiting.send(decision).is_ok();
        if !delivered {
            self.shared.send(Event::GaveUp { id });
        }
        delivered
    }

    /// Listens on one more port of this Mac, so that what arrives there can be told apart
    /// from the rest, and returns it. The events of its requests carry that port.
    pub async fn listen(&mut self) -> Result<u16, ProxyError> {
        let listener = TcpListener::bind((self.address.ip(), 0)).await?;
        let port = listener.local_addr()?.port();
        let listening = serve(&self.server, listener, self.shared.clone())?;
        self.listening.push(listening);
        Ok(port)
    }

    /// Moves the proxy to another port of this Mac. What is open goes on by itself. The port of
    /// the network closes, until [`RunningProxy::follow_network`] opens it again.
    pub async fn move_to(&mut self, port: u16) -> Result<u16, ProxyError> {
        if port == self.address.port() {
            return Ok(port);
        }
        // The new port first: one that is taken leaves the proxy where it is.
        let listener = TcpListener::bind((self.address.ip(), port)).await?;
        let address = listener.local_addr()?;
        let listening = serve(&self.server, listener, self.shared.clone())?;
        let old = std::mem::replace(&mut self.listening[0], listening);
        let network = self.network.take().map(|(_, listening)| listening);
        self.shared.set_network_address(None);
        end(network.into_iter().chain([old]), CLOSE_WAIT).await;
        self.shared.ports().remove(&self.address.port());
        self.address = address;
        Ok(address.port())
    }

    /// Speaks HTTP/2 with the apps and the servers that do, or HTTP/1.1 only. It applies to
    /// the connections made from now on.
    pub fn set_http2(&self, on: bool) {
        self.server.certificates.set_http2(on);
        self.server.connector.set_http2(on);
    }

    /// How many exchanges are remembered. The oldest go first.
    pub fn set_kept(&self, count: usize) {
        self.shared.captures().set_limit(count);
    }

    /// Stops taking connections. Those still open after a moment are dropped.
    pub async fn stop(self) {
        let network = self.network.map(|(_, listening)| listening);
        end(self.listening.into_iter().chain(network), STOP_WAIT).await;
    }

    /// Uses the approvals kept in a file, in place of those of this run only.
    pub fn set_approvals(&self, approvals: Approvals) {
        *self.shared.approvals() = approvals;
    }

    /// Opens the proxy to the local network, on the port it already has, or closes it. It is
    /// open while a device is being connected, or while one of this network is allowed.
    /// Returns the address devices reach it at.
    pub async fn follow_network(
        &mut self,
        connecting: bool,
        network: Option<&LocalNetwork>,
    ) -> Result<Option<SocketAddr>, ProxyError> {
        let wanted = {
            let mut approvals = self.shared.approvals();
            // A router that cannot be told apart is kept apart by the address of the Mac,
            // and what is decided there is not written.
            let router = network.map(|network| match network.router.as_str() {
                "" => format!("?{}", network.address),
                router => router.to_owned(),
            });
            approvals.on_network(&router.unwrap_or_default());
            let wanted = connecting || approvals.any_allowed();
            network.filter(|_| wanted).map(|network| network.address)
        };

        if self.network.as_ref().map(|(address, _)| *address) != wanted {
            if let Some((_, listening)) = self.network.take() {
                self.shared.set_network_address(None);
                // Only the port has to be free: what is still open goes on by itself, and is
                // asked about at each request. The app waits for this call.
                end([listening], CLOSE_WAIT).await;
            }
            if let Some(address) = wanted {
                let listener = TcpListener::bind((address, self.address.port())).await?;
                let listening = serve(&self.server, listener, self.shared.clone())?;
                self.shared.set_network_address(Some(address));
                self.network = Some((address, listening));
            }
        }
        let port = self.address.port();
        Ok(wanted.map(|address| SocketAddr::new(address, port)))
    }

    /// Lets a device use the proxy, or not. `false` when it never tried.
    pub fn decide_device(&self, address: IpAddr, allowed: bool) -> std::io::Result<bool> {
        self.shared.approvals().decide(address, allowed)
    }

    /// The certificate that devices install, as PEM.
    pub fn certificate_pem(&self) -> String {
        self.shared.certificate_pem()
    }

    /// Signs with another authority from now on. Devices have to trust its certificate.
    pub fn set_authority(&self, authority: CertificateAuthority) {
        let pem = self.shared.certificate_pem.write();
        let mut pem = pem.unwrap_or_else(PoisonError::into_inner);
        authority.certificate_pem().clone_into(&mut pem);
        self.server.certificates.set_authority(authority);
    }

    /// Asks the user about each new device of the network, or allows them all.
    pub fn set_only_approved(&self, only_approved: bool) {
        self.shared.approvals().set_open(!only_approved);
    }

    /// Names a device of the network that the user decided about.
    pub fn rename_device(&self, address: IpAddr, name: &str) -> std::io::Result<bool> {
        self.shared.approvals().rename(address, name)
    }

    /// Drops what was said about a device, which is asked about again.
    pub fn forget_device(&self, address: IpAddr) -> std::io::Result<bool> {
        self.shared.approvals().forget(address)
    }

    /// The devices of this network the user decided about.
    pub fn known_devices(&self) -> Vec<KnownDevice> {
        self.shared.approvals().devices()
    }
}

/// Stops taking connections on ports. Those still open after a moment are dropped.
async fn end(listening: impl IntoIterator<Item = Listening>, wait: Duration) {
    let mut tasks = Vec::new();
    for listening in listening {
        let _ = listening.stop.send(());
        tasks.push(listening.task);
    }
    let deadline = tokio::time::Instant::now() + wait;
    for mut task in tasks {
        if tokio::time::timeout_at(deadline, &mut task).await.is_err() {
            task.abort();
            // The port is free once the task is gone.
            let _ = task.await;
        }
    }
}

/// Starts the proxy on the current Tokio runtime. It sends what happens to `events`.
pub async fn start(
    config: Config,
    events: UnboundedSender<Event>,
) -> Result<RunningProxy, ProxyError> {
    let provider = Arc::new(aws_lc_rs::default_provider());

    // Servers are checked as the system checks them, so that what the Mac trusts, including the
    // authority of a company, is trusted here too.
    let verifier = Verifier::new_with_extra_roots(config.extra_roots, provider.clone())?;
    let upstream = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let company = company::Route::default();
    let connector = Connector::new(upstream.clone(), company.clone());
    let upstream = Arc::new(upstream);

    refusals::listen();
    let listener = TcpListener::bind(config.listen).await?;
    let shared = Arc::new(Shared {
        certificate_pem: RwLock::new(config.authority.certificate_pem().to_owned()),
        approvals: Mutex::default(),
        network: Mutex::default(),
        ports: Mutex::default(),
        came_through: Mutex::default(),
        left: Mutex::default(),
        hosts: Mutex::new(Hosts::new(config.hosts)),
        session: Mutex::default(),
        folder: Mutex::default(),
        paused: AtomicBool::new(false),
        mocks: AtomicBool::new(true),
        scenario: Mutex::default(),
        profiles: Mutex::default(),
        stopping: AtomicBool::new(true),
        breakpoints: RwLock::default(),
        held: Mutex::default(),
        one_shots: Mutex::default(),
        captures: Mutex::default(),
        events,
        next_id: AtomicU64::new(1),
        upstream: upstream.clone(),
        company,
        live: Mutex::default(),
        holding: AtomicBool::new(false),
    });
    let address = listener.local_addr()?;
    let server = Server {
        certificates: Certificates::new(config.authority, provider),
        connector,
        upstream,
    };
    let listening = serve(&server, listener, shared.clone())?;

    Ok(RunningProxy {
        address,
        shared,
        server,
        listening: vec![listening],
        network: None,
    })
}

/// Takes the connections of one port.
fn serve(
    server: &Server,
    listener: TcpListener,
    shared: Arc<Shared>,
) -> Result<Listening, ProxyError> {
    let via = listener.local_addr()?.port();
    shared.ports().insert(via);
    let (stop, stopped) = oneshot::channel::<()>();
    let proxy = Proxy::builder()
        .with_listener(listener)
        .with_ca(server.certificates.clone())
        .with_http_connector(server.connector.clone())
        .with_websocket_connector(Websocket::Rustls(server.upstream.clone()))
        .with_http_handler(Handler::new(shared, via))
        .with_graceful_shutdown(async {
            let _ = stopped.await;
        })
        .build()?;
    Ok(Listening {
        stop,
        task: tokio::spawn(proxy.start()),
    })
}

/// A listed host, as Settings shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRule {
    pub pattern: String,
    pub action: HostAction,
    pub source: HostSource,
}

/// Why a host is listed: where it was listed first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostSource {
    /// In the open project.
    Project,
    /// By Mockeca, before the user said anything.
    Default,
    /// By the user, in this app.
    User,
}

/// A device, by its address and the port of this Mac it arrived at, and a host.
type Visit = (IpAddr, u16, String);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The listed hosts: those the proxy started with, then those of the project, then those
/// chosen while it runs, each level over the one before.
struct Hosts {
    first: HostPolicy,
    of_project: Vec<(String, HostAction)>,
    chosen: Vec<(String, HostAction)>,
    /// The hosts of the start that the user took off the list.
    without: Vec<String>,
    policy: HostPolicy,
}

impl Hosts {
    fn new(first: HostPolicy) -> Self {
        Self {
            policy: first.clone(),
            first,
            of_project: Vec::new(),
            chosen: Vec::new(),
            without: Vec::new(),
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        change(self);
        let mut policy = self.first.clone();
        for pattern in &self.without {
            policy.remove(pattern);
        }
        for (pattern, action) in self.of_project.iter().chain(&self.chosen) {
            policy.set(pattern, *action);
        }
        self.policy = policy;
    }

    /// Those of the project, those of the start, then the ones the user added.
    fn rules(&self) -> Vec<HostRule> {
        let of_project = self.of_project.iter().map(|(pattern, _)| pattern.as_str());
        let of_start = self.first.listed().map(|(pattern, _)| pattern);
        let of_start = of_start.filter(|&pattern| {
            let mut without = self.without.iter();
            !without.any(|gone| normalized(gone) == pattern)
        });
        let chosen = self.chosen.iter().map(|(pattern, _)| pattern.as_str());
        let listed = of_project
            .map(|pattern| (pattern, HostSource::Project))
            .chain(of_start.map(|pattern| (pattern, HostSource::Default)))
            .chain(chosen.map(|pattern| (pattern, HostSource::User)));

        let mut rules: Vec<HostRule> = Vec::new();
        for (pattern, source) in listed {
            let pattern = normalized(pattern);
            if rules.iter().any(|rule| rule.pattern == pattern) {
                continue;
            }
            let action = self.policy.listed().find(|(listed, _)| *listed == pattern);
            if let Some((_, action)) = action {
                rules.push(HostRule {
                    pattern,
                    action,
                    source,
                });
            }
        }
        rules
    }
}

struct Shared {
    /// The certificate devices install.
    certificate_pem: RwLock<String>,
    approvals: Mutex<Approvals>,
    /// The address of this Mac on the local network, while the proxy is open to it.
    network: Mutex<Option<IpAddr>>,
    /// The ports the proxy listens on.
    ports: Mutex<HashSet<u16>>,
    /// The hosts each device, by address and port of arrival, sent a request to through TLS.
    came_through: Mutex<HashSet<Visit>>,
    /// The hosts a device left with no request, once.
    left: Mutex<HashSet<Visit>>,
    /// The user can change it while the proxy runs, as well as what follows.
    hosts: Mutex<Hosts>,
    session: Mutex<Session>,
    /// The folder of the project in use.
    folder: Mutex<Option<PathBuf>>,
    /// The active scenario of the project, by name.
    scenario: Mutex<Option<String>>,
    profiles: Mutex<Profiles>,
    paused: AtomicBool,
    /// Whether the mocks are active.
    mocks: AtomicBool,
    /// Whether the breakpoints are active.
    stopping: AtomicBool,
    breakpoints: RwLock<HashSet<Breakpoint>>,
    /// One channel for each request held, so that none waits for another.
    held: Mutex<HashMap<u64, oneshot::Sender<Decision>>>,
    /// The responses picked for one call that has not come yet.
    one_shots: Mutex<HashMap<Breakpoint, Mock>>,
    /// What was said in each exchange, for the inspector.
    captures: Mutex<Captures>,
    events: UnboundedSender<Event>,
    next_id: AtomicU64,
    /// How servers are checked, for the connections the handler opens itself.
    upstream: Arc<ClientConfig>,
    company: company::Route,
    /// The connections that stay open, by the id of their request.
    live: Mutex<live::Connections>,
    /// Whether the messages of the servers wait to be released.
    holding: AtomicBool,
}

impl Shared {
    fn active(&self) -> MutexGuard<'_, Option<String>> {
        lock(&self.scenario)
    }

    fn profiles(&self) -> MutexGuard<'_, Profiles> {
        lock(&self.profiles)
    }

    /// The device behind a request that came from an address to a port of this Mac.
    fn device_id(&self, from: IpAddr, via: u16) -> DeviceId {
        if self.is_device(from) {
            DeviceId::Network(from.to_canonical())
        } else {
            DeviceId::Local(via)
        }
    }

    fn knows(&self, name: Option<&str>) -> bool {
        name.is_none_or(|name| {
            let session = self.session();
            let mut scenarios = session.project().scenarios.iter();
            scenarios.any(|scenario| scenario.name == name)
        })
    }

    /// A request of a device came through TLS: it accepted the certificate.
    fn came_through(&self, device: IpAddr, via: u16, host: &str) {
        let visit = (device.to_canonical(), via, host.to_owned());
        lock(&self.came_through).insert(visit);
    }

    /// A tunnel to `host` ended with no request, in a way that may say the certificate was
    /// not accepted.
    fn refused(&self, client: SocketAddr, host: &str, ending: Ending, via: u16) {
        let device = client.ip().to_canonical();
        let visit = (device, via, host.to_owned());
        let came_through = lock(&self.came_through);
        let trusted = came_through
            .iter()
            .any(|(of, at, _)| *of == device && *at == via);
        let read_before = came_through.contains(&visit);
        drop(came_through);
        // Clients open connections they end up not using: to a host they get through to,
        // leaving in silence says nothing.
        if ending == Ending::Silent && read_before {
            return;
        }
        // Once may be a client that gave up; the second time it is the certificate.
        if ending != Ending::Refused && lock(&self.left).insert(visit) {
            return;
        }
        self.send(Event::Refused {
            host: host.to_owned(),
            from: self.is_device(device).then_some(device),
            via,
            trusted,
        });
    }

    fn certificate_pem(&self) -> String {
        let pem = self.certificate_pem.read();
        pem.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn approvals(&self) -> MutexGuard<'_, Approvals> {
        self.approvals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn ports(&self) -> MutexGuard<'_, HashSet<u16>> {
        self.ports.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn network_address(&self) -> Option<IpAddr> {
        *self.network.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether an address is of a device of the network, and not of this Mac.
    fn is_device(&self, address: IpAddr) -> bool {
        let address = address.to_canonical();
        !address.is_loopback() && self.network_address() != Some(address)
    }

    fn set_network_address(&self, address: Option<IpAddr>) {
        *self.network.lock().unwrap_or_else(PoisonError::into_inner) = address;
    }

    fn hosts(&self) -> MutexGuard<'_, Hosts> {
        self.hosts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn folder(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.folder.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn captures(&self) -> MutexGuard<'_, Captures> {
        self.captures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    fn mocks_active(&self) -> bool {
        self.mocks.load(Ordering::Relaxed)
    }

    fn breakpoints_active(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    fn action(&self, host: &str) -> HostAction {
        self.hosts().policy.action(host)
    }

    fn send(&self, event: Event) {
        // Nobody listening is fine: traffic must flow anyway.
        let _ = self.events.send(event);
    }

    fn log(&self, id: u64, step: Step) {
        let started = self
            .captures()
            .get(id)
            .and_then(|record| record.marks.started);
        let after = started.map_or(Duration::ZERO, |started| started.elapsed());
        self.send(Event::Log { id, step, after });
    }

    fn held(&self) -> MutexGuard<'_, HashMap<u64, oneshot::Sender<Decision>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn one_shots(&self) -> MutexGuard<'_, HashMap<Breakpoint, Mock>> {
        self.one_shots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The response picked for this call, which is used up.
    fn one_shot(&self, method: &Method, host: &str, path: &str) -> Option<Mock> {
        self.one_shots().remove(&Breakpoint {
            side: Side::Request,
            method: method.to_string(),
            host: host.to_owned(),
            path: path.to_owned(),
        })
    }

    fn stops(&self, method: &Method, host: &str, path: &str, side: Side) -> bool {
        let breakpoints = &self.breakpoints;
        let breakpoints = breakpoints.read().unwrap_or_else(PoisonError::into_inner);
        breakpoints.iter().any(|breakpoint| {
            breakpoint.method == method.as_str()
                && breakpoint.host == host
                && breakpoint.path == path
                && breakpoint.side == side
        })
    }

    /// Waits for the decision about one request.
    async fn hold(&self, id: u64, side: Side, origin: Origin) -> Decision {
        let (decide, decided) = oneshot::channel();
        self.held().insert(id, decide);
        let _waiting = Waiting { shared: self, id };
        self.send(Event::Held { id, side, origin });
        let since = Instant::now();
        // The sender stays in the map until it is used, so this does not fail.
        let decision = decided.await.unwrap_or(Decision::Continue);
        self.captures()
            .change(id, |record| record.marks.held += since.elapsed());
        decision
    }
}

/// `hyper` drops the request of an app that closed its connection: this notices it.
struct Waiting<'a> {
    shared: &'a Shared,
    id: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        // Still there means that nobody decided.
        if self.shared.held().remove(&self.id).is_some() {
            self.shared.send(Event::GaveUp { id: self.id });
        }
    }
}
