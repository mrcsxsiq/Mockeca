//! A proxy and a server to test it with, shared by the test files.

// Each test file uses its own part of this.
#![allow(dead_code)]

use std::{
    convert::Infallible,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt, stream};
use http_body_util::{BodyExt, Full, StreamBody, combinators::BoxBody};
use hudsucker::tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, handshake::derive_accept_key, protocol::Role},
};
use hyper::{
    Request, Response,
    body::{Bytes, Frame, Incoming},
    header::HeaderValue,
    service::service_fn,
};
use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    server::conn::auto,
};
use mockeca_core::{
    ca::CertificateAuthority,
    hosts::{HostAction, HostPolicy},
    proxy::{self, Breakpoint, Config, Event, RunningProxy, Side, Step},
    secrets::InMemory,
};
use rustls_pki_types::CertificateDer;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinHandle,
    time::timeout,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, crypto::aws_lc_rs},
};

pub const SOON: Duration = Duration::from_secs(10);

pub struct Bench {
    pub origin: SocketAddr,
    pub origin_ca: CertificateDer<'static>,
    pub running: RunningProxy,
    pub proxy_ca: CertificateDer<'static>,
    events: mpsc::UnboundedReceiver<Event>,
    calls: Arc<AtomicUsize>,
    steps: Vec<Step>,
    done: Vec<Event>,
}

impl Bench {
    /// An HTTPS origin, and a proxy that has `pattern` listed with `action`.
    pub async fn start(pattern: &str, action: HostAction) -> Self {
        Self::start_for("localhost", pattern, action).await
    }

    /// As [`Bench::start`], with an origin whose certificate is for `name`.
    pub async fn start_for(name: &'static str, pattern: &str, action: HostAction) -> Self {
        let origin_authority = authority();
        let origin_ca = origin_authority.certificate_der().clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let origin = tls_origin(&origin_authority, name, calls.clone()).await;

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
            steps: Vec::new(),
            done: Vec::new(),
        }
    }

    pub fn stop_at(&self, method: &str, path: &str) {
        self.running.set_breakpoint(breakpoint(method, path), true);
    }

    /// Sends a request through the proxy, without waiting for its answer.
    pub fn send(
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
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn https(&self, host: &str, path: &str) -> String {
        format!("https://{host}:{}{path}", self.origin.port())
    }

    /// A client that goes through the proxy and trusts `root` only.
    pub fn client(&self, root: CertificateDer<'static>) -> reqwest::Client {
        let proxy = reqwest::Proxy::all(format!("http://{}", self.running.address())).unwrap();
        reqwest::Client::builder()
            .proxy(proxy)
            .tls_certs_only([reqwest::Certificate::from_der(&root).unwrap()])
            .timeout(SOON)
            .build()
            .unwrap()
    }

    /// The next event that is not a line of the log, or the end of an answer: those wait for
    /// [`Bench::steps`] and [`Bench::done`].
    pub async fn next(&mut self) -> Event {
        loop {
            match self.receive().await {
                Event::Log { step, .. } => self.steps.push(step),
                done @ Event::Done { .. } => self.done.push(done),
                event => return event,
            }
        }
    }

    /// The end of the next answer that the app got whole.
    pub async fn done(&mut self) -> Event {
        while self.done.is_empty() {
            match self.receive().await {
                Event::Log { step, .. } => self.steps.push(step),
                done @ Event::Done { .. } => self.done.push(done),
                _ => {}
            }
        }
        self.done.remove(0)
    }

    /// The steps logged so far, up to the delivery of an answer.
    pub async fn steps(&mut self) -> Vec<Step> {
        while !matches!(self.steps.last(), Some(Step::Delivered { .. })) {
            if let Event::Log { step, .. } = self.receive().await {
                self.steps.push(step);
            }
        }
        std::mem::take(&mut self.steps)
    }

    async fn receive(&mut self) -> Event {
        timeout(SOON, self.events.recv()).await.unwrap().unwrap()
    }
}

/// A tunnel through the proxy of the bench, as an app opens one.
pub async fn tunnel(bench: &Bench, authority: &str) -> Result<TcpStream, std::io::Error> {
    let mut stream = TcpStream::connect(bench.running.address()).await?;
    let connect = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
    stream.write_all(connect.as_bytes()).await?;
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        answer.push(stream.read_u8().await?);
    }
    Ok(stream)
}

pub fn breakpoint(method: &str, path: &str) -> Breakpoint {
    Breakpoint {
        side: Side::Request,
        method: method.to_owned(),
        host: "localhost".to_owned(),
        path: path.to_owned(),
    }
}

/// Whether the app got a network error, and no answer. Over `HTTP/2` the status now and then
/// leaves before the stream is reset, and the app then fails reading the body.
pub async fn failed(answer: reqwest::Result<reqwest::Response>) -> bool {
    match answer {
        Err(_) => true,
        Ok(answer) => answer.bytes().await.is_err(),
    }
}

pub fn authority() -> CertificateAuthority {
    CertificateAuthority::load_or_create(&InMemory::default()).unwrap()
}

/// A WebSocket that says hello and then echoes, or a refusal at `/refused`. Its answer tells
/// what the request asked for.
fn socket(mut req: Request<Incoming>) -> Response<BoxBody<Bytes, Infallible>> {
    if req.uri().path() == "/refused" {
        let body = BoxBody::new(Full::new(Bytes::from("who are you?")));
        return Response::builder().status(401).body(body).unwrap();
    }
    let asked = |name: &str| {
        let value = req.headers().get(name).cloned();
        value.unwrap_or_else(|| HeaderValue::from_static("none"))
    };
    let key = asked("sec-websocket-key");
    let mut response = Response::builder()
        .status(101)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-accept", derive_accept_key(key.as_bytes()))
        .header("x-asked-extensions", asked("sec-websocket-extensions"));
    // `/quiet` takes no notice of subprotocols, as some servers do.
    let protocols = req.headers().get("sec-websocket-protocol").cloned();
    if let Some(first) = protocols.filter(|_| req.uri().path() != "/quiet") {
        let first = first.to_str().unwrap().split(',').next().unwrap().trim();
        response = response.header("sec-websocket-protocol", first);
    }

    let upgrade = hyper::upgrade::on(&mut req);
    tokio::spawn(async move {
        let upgraded = TokioIo::new(upgrade.await.unwrap());
        let mut socket = WebSocketStream::from_raw_socket(upgraded, Role::Server, None).await;
        socket.send(Message::text("hello")).await.unwrap();
        while let Some(Ok(message)) = socket.next().await {
            if message.is_text() || message.is_binary() {
                socket.send(message).await.unwrap();
            }
        }
    });
    let body = BoxBody::new(Full::new(Bytes::new()));
    response.body(body).unwrap()
}

/// Two events and a comment, in pieces that do not end where the events do.
fn events(req: &Request<Incoming>) -> Response<BoxBody<Bytes, Infallible>> {
    let encoding = req.headers().get("accept-encoding").cloned();
    let pieces = [
        "data: 1\n",
        "\n: still here\n\nevent: done\nda",
        "ta: 2\n\n",
    ];
    let pieces = pieces.map(|piece| Ok(Frame::data(Bytes::from(piece))));
    Response::builder()
        .header("content-type", "text/event-stream")
        .header(
            "x-asked-encoding",
            encoding.unwrap_or_else(|| HeaderValue::from_static("none")),
        )
        .body(BoxBody::new(StreamBody::new(stream::iter(pieces))))
        .unwrap()
}

/// Answers 201 with the body it received.
/// Answers with the body it received, and with the encoding that `x-encoding` asks for. At
/// `/endless`, it sends a first piece and never ends.
async fn echo(req: Request<Incoming>) -> Result<Response<BoxBody<Bytes, Infallible>>, Infallible> {
    if req.headers().contains_key("upgrade") {
        return Ok(socket(req));
    }
    if req.uri().path() == "/events" {
        return Ok(events(&req));
    }
    let version = format!("{:?}", req.version());
    let mut response = Response::builder().status(201).header("x-version", version);
    if let Some(encoding) = req.headers().get("x-encoding") {
        response = response.header("content-encoding", encoding);
    }
    let body = if req.uri().path() == "/endless" {
        let first = stream::once(async { Ok(Frame::data(Bytes::from("data: 1\n\n"))) });
        BoxBody::new(StreamBody::new(first.chain(stream::pending())))
    } else {
        let received = req.into_body().collect().await.unwrap().to_bytes();
        BoxBody::new(Full::new(received))
    };
    Ok(response.body(body).unwrap())
}

async fn tls_origin(
    authority: &CertificateAuthority,
    name: &str,
    calls: Arc<AtomicUsize>,
) -> SocketAddr {
    let leaf = authority.issue(name).unwrap();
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
                    .serve_connection_with_upgrades(TokioIo::new(socket), service)
                    .await;
            });
        }
    });

    address
}

pub async fn plain_origin() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let _ = auto::Builder::new(TokioExecutor::new())
                    .serve_connection_with_upgrades(TokioIo::new(socket), service_fn(echo))
                    .await;
            });
        }
    });

    address
}
