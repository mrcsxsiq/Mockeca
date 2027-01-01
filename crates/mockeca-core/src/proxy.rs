//! Forwards HTTP and HTTPS, reading only the hosts the user chose.
//!
//! Built on `hudsucker` (`docs/decisions/0001-proxy.md`). The events keep what was captured as it
//! was: whoever saves, copies or prints them must mask it first (SPEC section 9).

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    net::SocketAddr,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use hudsucker::{
    Body, HttpContext, HttpHandler, Proxy, RequestOrResponse,
    certificate_authority::CertificateAuthority as Issuer,
    hyper::{
        Method, Request, Response, StatusCode, Uri,
        header::{CONTENT_TYPE, HeaderValue},
        http::uri::Authority,
    },
    hyper_util::client::legacy,
    rustls::{ClientConfig, ServerConfig, crypto::CryptoProvider, crypto::aws_lc_rs},
    tokio_tungstenite::Connector,
};
use rustls_pki_types::CertificateDer;
use rustls_platform_verifier::Verifier;
use tokio::{
    net::TcpListener,
    sync::{mpsc::UnboundedSender, oneshot},
    task::JoinHandle,
};

use crate::{
    ca::CertificateAuthority,
    hosts::{HostAction, HostPolicy},
};

/// How long [`RunningProxy::stop`] waits for open connections.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// Where requests are held before they go to the server. The query does not count.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Breakpoint {
    pub method: String,
    pub host: String,
    pub path: String,
}

/// What to do with a request that is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Send it to the server as it came.
    Continue,
    /// Answer the app with this JSON, byte for byte. The server is not called.
    Answer { status: u16, body: String },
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
        at: SystemTime,
    },
    Response {
        id: u64,
        status: u16,
    },
    /// The request stopped at a breakpoint and waits for [`RunningProxy::decide`].
    Held {
        id: u64,
    },
    /// The app closed the connection while the request was held.
    GaveUp {
        id: u64,
    },
    /// The app got the answer given to a held request, not one from the server.
    Answered {
        id: u64,
        status: u16,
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
    stop: oneshot::Sender<()>,
    task: JoinHandle<Result<(), hudsucker::Error>>,
}

impl RunningProxy {
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Lists a host. It applies to the connections made from now on.
    pub fn set_host(&self, pattern: &str, action: HostAction) {
        let hosts = &self.shared.hosts;
        let mut hosts = hosts.write().unwrap_or_else(PoisonError::into_inner);
        hosts.set(pattern, action);
    }

    /// Adds or removes a breakpoint. It applies to the requests made from now on.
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

    /// Stops taking connections. Those still open after a moment are dropped.
    pub async fn stop(mut self) {
        let _ = self.stop.send(());
        if tokio::time::timeout(STOP_WAIT, &mut self.task)
            .await
            .is_err()
        {
            self.task.abort();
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
    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_tls_config(upstream.clone())
        .https_or_http()
        .enable_http1()
        .enable_http2()
        .build();

    let listener = TcpListener::bind(config.listen).await?;
    let shared = Arc::new(Shared {
        hosts: RwLock::new(config.hosts),
        breakpoints: RwLock::default(),
        held: Mutex::default(),
        events,
        next_id: AtomicU64::new(1),
    });
    let address = listener.local_addr()?;
    let (stop, stopped) = oneshot::channel::<()>();
    let proxy = Proxy::builder()
        .with_listener(listener)
        .with_ca(Certificates {
            authority: config.authority,
            provider,
            cache: Mutex::default(),
        })
        .with_http_connector(connector)
        .with_websocket_connector(Connector::Rustls(Arc::new(upstream)))
        .with_http_handler(Handler {
            shared: shared.clone(),
            current: None,
        })
        .with_graceful_shutdown(async {
            let _ = stopped.await;
        })
        .build()?;

    Ok(RunningProxy {
        address,
        shared,
        stop,
        task: tokio::spawn(proxy.start()),
    })
}

/// The server side of the TLS connections with the app, one certificate for each host.
struct Certificates {
    authority: CertificateAuthority,
    provider: Arc<CryptoProvider>,
    cache: Mutex<HashMap<String, Arc<ServerConfig>>>,
}

impl Issuer for Certificates {
    async fn gen_server_config(&self, authority: &Authority) -> Arc<ServerConfig> {
        let host = authority.host().to_ascii_lowercase();
        let mut cache = self.cache.lock().expect("no panic while the cache is held");
        cache
            .entry(host)
            .or_insert_with_key(|host| {
                // `hudsucker` gives no way to fail here. A host taken from a request makes a
                // certificate, and a panic would end only this connection.
                let leaf = self
                    .authority
                    .issue(host)
                    .expect("certificate for the host");
                let mut config = ServerConfig::builder_with_provider(self.provider.clone())
                    .with_safe_default_protocol_versions()
                    .expect("protocol versions of the provider")
                    .with_no_client_auth()
                    .with_single_cert(vec![leaf.certificate], leaf.private_key)
                    .expect("key of the certificate");
                config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
                Arc::new(config)
            })
            .clone()
    }
}

struct Shared {
    /// The user can change it while the proxy runs, as well as the breakpoints.
    hosts: RwLock<HostPolicy>,
    breakpoints: RwLock<HashSet<Breakpoint>>,
    /// One channel for each request held, so that none waits for another.
    held: Mutex<HashMap<u64, oneshot::Sender<Decision>>>,
    events: UnboundedSender<Event>,
    next_id: AtomicU64,
}

impl Shared {
    fn policy(&self) -> RwLockReadGuard<'_, HostPolicy> {
        self.hosts.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, event: Event) {
        // Nobody listening is fine: traffic must flow anyway.
        let _ = self.events.send(event);
    }

    fn held(&self) -> MutexGuard<'_, HashMap<u64, oneshot::Sender<Decision>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stops(&self, method: &Method, host: &str, path: &str) -> bool {
        let breakpoints = &self.breakpoints;
        let breakpoints = breakpoints.read().unwrap_or_else(PoisonError::into_inner);
        breakpoints.iter().any(|breakpoint| {
            breakpoint.method == method.as_str()
                && breakpoint.host == host
                && breakpoint.path == path
        })
    }

    /// Waits for the decision about one request.
    async fn hold(&self, id: u64) -> Decision {
        let (decide, decided) = oneshot::channel();
        self.held().insert(id, decide);
        let _waiting = Waiting { shared: self, id };
        self.send(Event::Held { id });
        // The sender stays in the map until it is used, so this does not fail.
        decided.await.unwrap_or(Decision::Continue)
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

/// `hudsucker` clones it for each request, so `current` pairs a response with its request.
#[derive(Clone)]
struct Handler {
    shared: Arc<Shared>,
    current: Option<u64>,
}

impl HttpHandler for Handler {
    async fn handle_request(
        &mut self,
        _ctx: &HttpContext,
        req: Request<Body>,
    ) -> RequestOrResponse {
        let uri = req.uri();
        let Some(host) = uri.host().map(str::to_owned) else {
            // Someone opened the address of the proxy as if it were a site.
            return plain(StatusCode::BAD_REQUEST, "This is the Mockeca proxy.\n").into();
        };

        let action = self.shared.policy().action(&host);
        match action {
            HostAction::Block => {
                self.shared.send(Event::Blocked { host });
                return plain(StatusCode::FORBIDDEN, "Blocked by Mockeca.\n").into();
            }
            HostAction::PassThrough => {
                let listed = self.shared.policy().is_listed(&host);
                self.shared.send(Event::PassedThrough { host, listed });
            }
            // The request that opens a tunnel says nothing; those inside it come next.
            HostAction::Read if req.method() == Method::CONNECT => {}
            HostAction::Read => {
                let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
                self.current = Some(id);
                let stops = self.shared.stops(req.method(), &host, uri.path());
                self.shared.send(request_event(id, req.method(), uri, host));
                if stops && let Decision::Answer { status, body } = self.shared.hold(id).await {
                    let response = json(status, body);
                    let status = response.status().as_u16();
                    self.shared.send(Event::Answered { id, status });
                    return response.into();
                }
            }
        }

        req.into()
    }

    async fn handle_response(&mut self, _ctx: &HttpContext, res: Response<Body>) -> Response<Body> {
        if let Some(id) = self.current {
            let status = res.status().as_u16();
            self.shared.send(Event::Response { id, status });
        }
        res
    }

    async fn handle_error(&mut self, _ctx: &HttpContext, error: legacy::Error) -> Response<Body> {
        if let Some(id) = self.current {
            let reason = with_causes(&error);
            self.shared.send(Event::Failed { id, reason });
        }
        plain(
            StatusCode::BAD_GATEWAY,
            "Mockeca could not reach the server.\n",
        )
    }

    async fn should_intercept_connect(&mut self, _ctx: &HttpContext, req: &Request<Body>) -> bool {
        req.uri()
            .host()
            .is_some_and(|host| self.shared.policy().action(host) == HostAction::Read)
    }
}

fn request_event(id: u64, method: &Method, uri: &Uri, host: String) -> Event {
    Event::Request {
        id,
        method: method.to_string(),
        scheme: uri.scheme_str().unwrap_or("http").to_owned(),
        host,
        port: uri.port_u16(),
        target: uri
            .path_and_query()
            .map_or_else(|| "/".to_owned(), ToString::to_string),
        at: SystemTime::now(),
    }
}

fn plain(status: StatusCode, text: &'static str) -> Response<Body> {
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = status;
    response
}

fn json(status: u16, body: String) -> Response<Body> {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    let json = HeaderValue::from_static("application/json");
    response.headers_mut().insert(CONTENT_TYPE, json);
    response
}

/// `hyper` says little on its own: the useful part is in the causes.
fn with_causes(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text = format!("{text}: {next}");
        cause = next.source();
    }
    text
}
