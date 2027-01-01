//! The proxy reads the hosts that are listed, tunnels the others and refuses the blocked ones.

use std::{
    convert::Infallible,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    server::conn::auto,
};
use mockeca_core::{
    ca::CertificateAuthority,
    hosts::{HostAction, HostPolicy},
    proxy::{self, Breakpoint, Config, Decision, Event, RunningProxy},
    secrets::InMemory,
};
use rustls_pki_types::CertificateDer;
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::timeout};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, crypto::aws_lc_rs},
};

const SOON: Duration = Duration::from_secs(10);

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_host_is_decrypted_and_its_requests_reported() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let sent = "{ \"b\" : 1.50, \"a\": \"\\u00e9\" }\n";

    let response = bench
        .client(bench.proxy_ca.clone())
        .post(bench.https("localhost", "/users?page=2"))
        .body(sent)
        .send()
        .await
        .unwrap();

    assert_eq!(response.version(), reqwest::Version::HTTP_2);
    assert_eq!(response.status(), 201);
    // Untouched, byte for byte.
    assert_eq!(response.bytes().await.unwrap(), sent.as_bytes());
    let request = bench.next().await;
    let Event::Request { at, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(
        request,
        Event::Request {
            id: 1,
            method: "POST".to_owned(),
            scheme: "https".to_owned(),
            host: "localhost".to_owned(),
            port: Some(bench.origin.port()),
            target: "/users?page=2".to_owned(),
            at,
        }
    );
    assert_eq!(bench.next().await, Event::Response { id: 1, status: 201 });
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unlisted_host_is_tunnelled() {
    let mut bench = Bench::start("example.com", HostAction::Read).await;

    // Trusting the origin only: this connects if the origin's certificate is the one shown.
    let response = bench
        .client(bench.origin_ca.clone())
        .get(bench.https("localhost", "/users"))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 201);
    assert_eq!(
        bench.next().await,
        Event::PassedThrough {
            host: "localhost".to_owned(),
            listed: false
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_can_be_read_while_the_proxy_runs() {
    let mut bench = Bench::start("example.com", HostAction::Read).await;

    bench.running.set_host("localhost", HostAction::Read);
    let response = bench
        .client(bench.proxy_ca.clone())
        .get(bench.https("localhost", "/users"))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 201);
    assert!(matches!(bench.next().await, Event::Request { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_host_is_refused() {
    let mut bench = Bench::start("localhost", HostAction::Block).await;

    let client = bench.client(bench.origin_ca.clone());
    let tunnel = client.get(bench.https("localhost", "/")).send().await;
    let plain = client.get("http://localhost:1/").send().await.unwrap();

    assert!(tunnel.is_err());
    assert_eq!(plain.status(), 403);
    for _ in 0..2 {
        assert_eq!(
            bench.next().await,
            Event::Blocked {
                host: "localhost".to_owned()
            }
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cannot_be_reached_is_a_502() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    // A port that nothing listens to.
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = unused.local_addr().unwrap().port();
    drop(unused);

    let response = bench
        .client(bench.proxy_ca.clone())
        .get(format!("https://localhost:{port}/down"))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 502);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    let Event::Failed { id, reason } = bench.next().await else {
        panic!("no failure was reported");
    };
    assert_eq!(id, 1);
    assert!(reason.to_lowercase().contains("connect"), "{reason}");
}

#[tokio::test(flavor = "multi_thread")]
async fn plain_http_is_forwarded_and_reported() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let address = plain_origin().await;

    let response = bench
        .client(bench.origin_ca.clone())
        .get(format!("http://localhost:{}/plain", address.port()))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 201);
    assert!(
        matches!(bench.next().await, Event::Request { scheme, target, .. }
            if scheme == "http" && target == "/plain")
    );
    assert_eq!(bench.next().await, Event::Response { id: 1, status: 201 });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_at_a_breakpoint_goes_on_when_told_to() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.stop_at("POST", "/orders");

    let request = bench.send("POST", "/orders?page=2", "sent");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(bench.next().await, Event::Held { id: 1 });
    assert_eq!(bench.calls(), 0);
    assert!(bench.running.decide(1, Decision::Continue));
    let response = request.await.unwrap().unwrap();

    assert_eq!(response.status(), 201);
    assert_eq!(response.bytes().await.unwrap(), "sent".as_bytes());
    assert_eq!(bench.next().await, Event::Response { id: 1, status: 201 });
    assert_eq!(bench.calls(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_reaches_the_app_and_the_server_is_not_called() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.stop_at("GET", "/user.json");
    let typed = "{ \"b\" : 1.50, \"a\": \"\\u00e9\" }\n";

    let request = bench.send("GET", "/user.json", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(bench.next().await, Event::Held { id: 1 });
    let answer = Decision::Answer {
        status: 418,
        body: typed.to_owned(),
    };
    assert!(bench.running.decide(1, answer));
    let response = request.await.unwrap().unwrap();

    assert_eq!(response.status(), 418);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_eq!(response.bytes().await.unwrap(), typed.as_bytes());
    assert_eq!(bench.next().await, Event::Answered { id: 1, status: 418 });
    assert_eq!(bench.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_request_does_not_delay_the_others() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.stop_at("GET", "/held");

    let held = bench.send("GET", "/held", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(bench.next().await, Event::Held { id: 1 });
    // Another path, and the same path with another method.
    for (method, path) in [("GET", "/free"), ("POST", "/held")] {
        let response = bench.send(method, path, "").await.unwrap().unwrap();
        assert_eq!(response.status(), 201);
    }

    assert!(!held.is_finished());
    assert!(bench.running.decide(1, Decision::Continue));
    assert_eq!(held.await.unwrap().unwrap().status(), 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_breakpoint_holds_nothing() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    bench.stop_at("GET", "/users");
    bench
        .running
        .set_breakpoint(breakpoint("GET", "/users"), false);

    let response = bench.send("GET", "/users", "").await.unwrap().unwrap();

    assert_eq!(response.status(), 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_stops_waiting_is_reported() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.stop_at("GET", "/slow");

    let request = bench.send("GET", "/slow", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(bench.next().await, Event::Held { id: 1 });
    // Dropping the client closes its connection, as a timeout in the app would.
    request.abort();

    assert_eq!(bench.next().await, Event::GaveUp { id: 1 });
    assert!(!bench.running.decide(1, Decision::Continue));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_port_is_free_after_stopping() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let address = bench.running.address();

    timeout(SOON, bench.running.stop()).await.unwrap();

    TcpListener::bind(address).await.unwrap();
}

struct Bench {
    origin: SocketAddr,
    origin_ca: CertificateDer<'static>,
    running: RunningProxy,
    proxy_ca: CertificateDer<'static>,
    events: mpsc::UnboundedReceiver<Event>,
    calls: Arc<AtomicUsize>,
}

impl Bench {
    /// An HTTPS origin, and a proxy that has `pattern` listed with `action`.
    async fn start(pattern: &str, action: HostAction) -> Self {
        let origin_authority = authority();
        let origin_ca = origin_authority.certificate_der().clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let origin = tls_origin(&origin_authority, calls.clone()).await;

        let authority = authority();
        let proxy_ca = authority.certificate_der().clone();
        let mut hosts = HostPolicy::default();
        hosts.set(pattern, action);
        let (sender, events) = mpsc::unbounded_channel();
        let config = Config {
            listen: "127.0.0.1:0".parse().unwrap(),
            hosts,
            authority,
            extra_roots: vec![origin_ca.clone()],
        };
        let running = proxy::start(config, sender).await.unwrap();

        Self {
            origin,
            origin_ca,
            running,
            proxy_ca,
            events,
            calls,
        }
    }

    fn stop_at(&self, method: &str, path: &str) {
        self.running.set_breakpoint(breakpoint(method, path), true);
    }

    /// Sends a request through the proxy, without waiting for its answer.
    fn send(
        &self,
        method: &str,
        path: &str,
        body: &'static str,
    ) -> JoinHandle<reqwest::Result<reqwest::Response>> {
        let client = self.client(self.proxy_ca.clone());
        let request = client
            .request(method.parse().unwrap(), self.https("localhost", path))
            .body(body);
        tokio::spawn(request.send())
    }

    /// How many requests reached the server.
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn https(&self, host: &str, path: &str) -> String {
        format!("https://{host}:{}{path}", self.origin.port())
    }

    /// A client that goes through the proxy and trusts `root` only.
    fn client(&self, root: CertificateDer<'static>) -> reqwest::Client {
        let proxy = reqwest::Proxy::all(format!("http://{}", self.running.address())).unwrap();
        reqwest::Client::builder()
            .proxy(proxy)
            .tls_certs_only([reqwest::Certificate::from_der(&root).unwrap()])
            .timeout(SOON)
            .build()
            .unwrap()
    }

    async fn next(&mut self) -> Event {
        timeout(SOON, self.events.recv()).await.unwrap().unwrap()
    }
}

fn breakpoint(method: &str, path: &str) -> Breakpoint {
    Breakpoint {
        method: method.to_owned(),
        host: "localhost".to_owned(),
        path: path.to_owned(),
    }
}

fn authority() -> CertificateAuthority {
    CertificateAuthority::load_or_create(&InMemory::default()).unwrap()
}

/// Answers 201 with the body it received.
async fn echo(req: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    let body = req.into_body().collect().await.unwrap().to_bytes();
    Ok(Response::builder()
        .status(201)
        .body(Full::new(body))
        .unwrap())
}

async fn tls_origin(authority: &CertificateAuthority, calls: Arc<AtomicUsize>) -> SocketAddr {
    let leaf = authority.issue("localhost").unwrap();
    let mut tls = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![leaf.certificate], leaf.private_key)
        .unwrap();
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(tls));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let acceptor = acceptor.clone();
            let calls = calls.clone();
            tokio::spawn(async move {
                let Ok(socket) = acceptor.accept(socket).await else {
                    return;
                };
                let service = service_fn(move |req| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    echo(req)
                });
                let _ = auto::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(socket), service)
                    .await;
            });
        }
    });

    address
}

async fn plain_origin() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let _ = auto::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(socket), service_fn(echo))
                    .await;
            });
        }
    });

    address
}
