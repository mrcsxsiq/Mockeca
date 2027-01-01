//! Forwards HTTP and HTTPS, reading only the hosts the user chose.
//!
//! Built on `hudsucker` (`docs/decisions/0001-proxy.md`). The events keep what was captured as it
//! was: whoever saves, copies or prints them must mask it first (SPEC section 9).

use std::{
    collections::HashMap,
    error::Error,
    net::SocketAddr,
    sync::{
        Arc, Mutex, PoisonError, RwLock, RwLockReadGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use hudsucker::{
    Body, HttpContext, HttpHandler, Proxy, RequestOrResponse,
    certificate_authority::CertificateAuthority as Issuer,
    hyper::{Method, Request, Response, StatusCode, Uri, http::uri::Authority},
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
    hosts: Arc<RwLock<HostPolicy>>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<Result<(), hudsucker::Error>>,
}

impl RunningProxy {
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Lists a host. It applies to the connections made from now on.
    pub fn set_host(&self, pattern: &str, action: HostAction) {
        let mut hosts = self.hosts.write().unwrap_or_else(PoisonError::into_inner);
        hosts.set(pattern, action);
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
    let hosts = Arc::new(RwLock::new(config.hosts));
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
            shared: Arc::new(Shared {
                hosts: hosts.clone(),
                events,
                next_id: AtomicU64::new(1),
            }),
            current: None,
        })
        .with_graceful_shutdown(async {
            let _ = stopped.await;
        })
        .build()?;

    Ok(RunningProxy {
        address,
        hosts,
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
    /// The user can change it while the proxy runs.
    hosts: Arc<RwLock<HostPolicy>>,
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
                self.shared.send(request_event(id, req.method(), uri, host));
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
