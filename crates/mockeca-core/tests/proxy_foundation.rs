//! What the proxy foundation has to do (SPEC section 10), checked against `hudsucker`.
//! The findings are in `docs/decisions/0001-proxy.md`.
//!
//! Everything runs on the loopback interface: an HTTPS origin with its own test CA, the proxy with
//! another one, and a client that goes through the proxy. The proxy reads `localhost` and tunnels
//! any other host.

use std::{
    collections::HashSet,
    convert::Infallible,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use http_body_util::{BodyExt, Full, StreamBody, combinators::UnsyncBoxBody};
use hudsucker::{
    Body, HttpContext, HttpHandler, Proxy, RequestOrResponse,
    certificate_authority::RcgenAuthority,
    futures::stream,
    hyper::{
        Method, Request, Response,
        body::{Bytes, Frame, Incoming},
        service::service_fn,
    },
    rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair},
    rustls::{
        ClientConfig, RootCertStore, ServerConfig,
        crypto::aws_lc_rs,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    },
};
use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    server::conn::auto,
};
use tokio::{net::TcpListener, sync::Semaphore, task::JoinSet, time::timeout};
use tokio_rustls::TlsAcceptor;

const SOON: Duration = Duration::from_secs(10);

#[tokio::test(flavor = "multi_thread")]
async fn pairs_each_response_with_its_request_over_http2() {
    let bench = Bench::start().await;
    let client = bench.client();
    // Open the HTTP/2 connection first, so that the requests below share it.
    bench.get(&client, "/echo/0").await;

    let mut requests = JoinSet::new();
    for number in 1..=50 {
        let (client, url) = (client.clone(), bench.url(&format!("/echo/{number}")));
        requests.spawn(async move {
            let response = client.get(url).send().await.unwrap();
            assert_eq!(response.version(), reqwest::Version::HTTP_2);
            assert_eq!(response.headers()["x-version"], "HTTP/2.0");
            assert_eq!(response.text().await.unwrap(), number.to_string());
        });
    }
    timeout(SOON, requests.join_all()).await.unwrap();

    // One connection from the client carried them all.
    assert_eq!(bench.log.connections.lock().unwrap().len(), 1);
    let pairs = bench.log.pairs.lock().unwrap().clone();
    assert_eq!(pairs.len(), 51);
    for (asked, answered) in pairs {
        assert_eq!(asked, answered);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn delivers_an_untouched_body_byte_for_byte() {
    let bench = Bench::start().await;
    let sent = "{ \"b\" : 1.50, \"a\":\"\\u00e9\", \"a\": 2 }\r\n\t";

    let response = bench
        .client()
        .post(bench.url("/body"))
        .header("content-type", "application/json")
        .body(sent)
        .send()
        .await
        .unwrap();

    assert_eq!(response.bytes().await.unwrap(), sent.as_bytes());
}

#[tokio::test(flavor = "multi_thread")]
async fn streams_a_body_before_it_ends() {
    assert_arrives_in_parts("/stream", "application/octet-stream").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn delivers_server_sent_events_one_at_a_time() {
    assert_arrives_in_parts("/sse", "text/event-stream").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tunnels_a_host_it_does_not_read_without_decrypting_it() {
    let bench = Bench::start().await;
    // This client trusts the origin only: it connects if it is shown the origin's certificate.
    let client = bench.client_trusting(&bench.origin_ca);

    let url = format!("https://127.0.0.1:{}/echo/7", bench.origin.port());
    let response = timeout(SOON, client.get(url).send())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(response.text().await.unwrap(), "7");
    assert!(bench.log.pairs.lock().unwrap().is_empty());
    // The same client is turned away from the host the proxy does read.
    assert!(client.get(bench.url("/echo/8")).send().await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_request_does_not_block_the_others() {
    holds_while_others_pass(20, Duration::ZERO).await;
}

/// Takes three minutes: `cargo test -p mockeca-core --test proxy_foundation -- --ignored`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "takes three minutes"]
async fn holds_a_request_for_minutes() {
    holds_while_others_pass(18, Duration::from_secs(10)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notices_that_an_http2_app_gave_up() {
    assert_notices_giving_up(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notices_that_an_http1_app_gave_up() {
    assert_notices_giving_up(true).await;
}

async fn assert_arrives_in_parts(path: &str, content_type: &str) {
    let bench = Bench::start().await;
    let mut response = bench.get(&bench.client(), path).await;
    assert_eq!(response.headers()["content-type"], content_type);

    // The origin sends the second part only when told to, so the first one cannot have been
    // waiting for the end of the body.
    let first = timeout(SOON, response.chunk()).await.unwrap().unwrap();
    assert_eq!(first.unwrap(), "data: one\n\n");
    bench.second_part.add_permits(1);
    let second = timeout(SOON, response.chunk()).await.unwrap().unwrap();
    assert_eq!(second.unwrap(), "data: two\n\n");
    // Nothing else comes. Over HTTP/2 the end of the body can show up as an empty chunk.
    while let Some(rest) = timeout(SOON, response.chunk()).await.unwrap().unwrap() {
        assert!(rest.is_empty());
    }
}

async fn holds_while_others_pass(rounds: u32, pause: Duration) {
    let bench = Bench::start().await;
    let client = bench.client();
    bench.get(&client, "/echo/0").await;

    let held = tokio::spawn(client.get(bench.url("/hold")).send());
    bench.log.wait_until_held().await;

    for number in 1..=rounds {
        tokio::time::sleep(pause).await;
        let response = bench.get(&client, &format!("/echo/{number}")).await;
        assert_eq!(response.text().await.unwrap(), number.to_string());
    }
    assert!(!held.is_finished());

    bench.log.release.add_permits(1);
    let response = timeout(SOON, held).await.unwrap().unwrap().unwrap();
    assert_eq!(response.text().await.unwrap(), "answered by the proxy");
    assert!(
        !bench
            .origin_paths
            .lock()
            .unwrap()
            .contains(&"/hold".to_owned())
    );
}

async fn assert_notices_giving_up(http1_only: bool) {
    let bench = Bench::start().await;
    let mut builder = bench.builder(&bench.proxy_ca);
    if http1_only {
        builder = builder.http1_only();
    }
    let client = builder.build().unwrap();

    let held = tokio::spawn(client.get(bench.url("/hold")).send());
    bench.log.wait_until_held().await;
    held.abort();
    drop(client);

    timeout(SOON, bench.log.abandoned.acquire())
        .await
        .expect("the proxy did not notice that the app gave up")
        .unwrap()
        .forget();
}

/// The origin, the proxy and what the proxy saw.
struct Bench {
    origin: SocketAddr,
    origin_ca: CertificateDer<'static>,
    origin_paths: Arc<Mutex<Vec<String>>>,
    second_part: Arc<Semaphore>,
    proxy: SocketAddr,
    proxy_ca: CertificateDer<'static>,
    log: Arc<Log>,
}

impl Bench {
    async fn start() -> Self {
        let (origin_ca, issuer) = certificate_authority("Origin test CA");
        let origin_paths = Arc::new(Mutex::new(Vec::new()));
        let second_part = Arc::new(Semaphore::new(0));
        let origin = start_origin(issuer, origin_paths.clone(), second_part.clone()).await;
        let log = Arc::new(Log::new());
        let (proxy, proxy_ca) = start_proxy(origin_ca.clone(), log.clone()).await;

        Self {
            origin,
            origin_ca,
            origin_paths,
            second_part,
            proxy,
            proxy_ca,
            log,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("https://localhost:{}{path}", self.origin.port())
    }

    fn builder(&self, trusted: &CertificateDer<'static>) -> reqwest::ClientBuilder {
        let proxy = reqwest::Proxy::all(format!("http://{}", self.proxy)).unwrap();
        let trusted = reqwest::Certificate::from_der(trusted).unwrap();
        reqwest::Client::builder()
            .proxy(proxy)
            .tls_certs_only([trusted])
    }

    fn client_trusting(&self, trusted: &CertificateDer<'static>) -> reqwest::Client {
        self.builder(trusted).build().unwrap()
    }

    /// A client that trusts the proxy's CA, as a prepared device does.
    fn client(&self) -> reqwest::Client {
        self.client_trusting(&self.proxy_ca)
    }

    async fn get(&self, client: &reqwest::Client, path: &str) -> reqwest::Response {
        timeout(SOON, client.get(self.url(path)).send())
            .await
            .unwrap()
            .unwrap()
    }
}

struct Log {
    /// Path of each request and the path the origin said it answered.
    pairs: Mutex<Vec<(String, String)>>,
    /// Client addresses the requests came from.
    connections: Mutex<HashSet<SocketAddr>>,
    held: Semaphore,
    release: Semaphore,
    abandoned: Semaphore,
}

impl Log {
    fn new() -> Self {
        Self {
            pairs: Mutex::default(),
            connections: Mutex::default(),
            held: Semaphore::new(0),
            release: Semaphore::new(0),
            abandoned: Semaphore::new(0),
        }
    }

    async fn wait_until_held(&self) {
        timeout(SOON, self.held.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();
    }
}

#[derive(Clone)]
struct Recorder {
    log: Arc<Log>,
    /// The handler is cloned for each request, so this pairs a response with its request.
    asked: String,
}

impl HttpHandler for Recorder {
    async fn handle_request(&mut self, ctx: &HttpContext, req: Request<Body>) -> RequestOrResponse {
        if req.method() == Method::CONNECT {
            return req.into();
        }
        self.log.connections.lock().unwrap().insert(ctx.client_addr);
        req.uri().path().clone_into(&mut self.asked);
        if self.asked != "/hold" {
            return req.into();
        }

        // Dropped before `release` means that the proxy gave up on this request.
        let mut notice = NoticeAbandon(Some(self.log.clone()));
        self.log.held.add_permits(1);
        self.log.release.acquire().await.unwrap().forget();
        notice.0 = None;
        Response::new(Body::from("answered by the proxy")).into()
    }

    async fn handle_response(&mut self, _ctx: &HttpContext, res: Response<Body>) -> Response<Body> {
        let answered = res.headers()["x-path"].to_str().unwrap().to_owned();
        let mut pairs = self.log.pairs.lock().unwrap();
        pairs.push((self.asked.clone(), answered));
        res
    }

    async fn should_intercept_connect(&mut self, _ctx: &HttpContext, req: &Request<Body>) -> bool {
        req.uri().host() == Some("localhost")
    }
}

struct NoticeAbandon(Option<Arc<Log>>);

impl Drop for NoticeAbandon {
    fn drop(&mut self) {
        if let Some(log) = &self.0 {
            log.abandoned.add_permits(1);
        }
    }
}

fn certificate_authority(name: &str) -> (CertificateDer<'static>, Issuer<'static, KeyPair>) {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(DnType::CommonName, name);
    let certificate = params.self_signed(&key).unwrap().der().clone();

    (certificate, Issuer::new(params, key))
}

async fn start_proxy(
    origin_ca: CertificateDer<'static>,
    log: Arc<Log>,
) -> (SocketAddr, CertificateDer<'static>) {
    let (proxy_ca, issuer) = certificate_authority("Proxy test CA");
    let authority = RcgenAuthority::new(issuer, 16, aws_lc_rs::default_provider());

    // Our own connector, here so that the proxy trusts the test origin. The engine can reach an
    // upstream proxy the same way.
    let mut roots = RootCertStore::empty();
    roots.add(origin_ca).unwrap();
    let tls = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_tls_config(tls)
        .https_or_http()
        .enable_http1()
        .enable_http2()
        .build();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let proxy = Proxy::builder()
        .with_listener(listener)
        .with_ca(authority)
        .with_http_connector(connector)
        .with_http_handler(Recorder {
            log,
            asked: String::new(),
        })
        .build()
        .unwrap();
    tokio::spawn(proxy.start());

    (address, proxy_ca)
}

type OriginBody = UnsyncBoxBody<Bytes, Infallible>;

async fn start_origin(
    issuer: Issuer<'static, KeyPair>,
    paths: Arc<Mutex<Vec<String>>>,
    second_part: Arc<Semaphore>,
) -> SocketAddr {
    let key = KeyPair::generate().unwrap();
    let names = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    let certificate = CertificateParams::new(names)
        .unwrap()
        .signed_by(&key, &issuer)
        .unwrap();
    let mut tls = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.der().clone()],
            PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )
        .unwrap();
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(tls));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let (acceptor, paths, second_part) =
                (acceptor.clone(), paths.clone(), second_part.clone());
            tokio::spawn(async move {
                let Ok(socket) = acceptor.accept(socket).await else {
                    return;
                };
                let service = service_fn(move |req| {
                    paths.lock().unwrap().push(req.uri().path().to_owned());
                    answer(req, second_part.clone())
                });
                let _ = auto::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(socket), service)
                    .await;
            });
        }
    });

    address
}

async fn answer(
    req: Request<Incoming>,
    second_part: Arc<Semaphore>,
) -> Result<Response<OriginBody>, Infallible> {
    let path = req.uri().path().to_owned();
    let response = Response::builder()
        .header("x-path", &path)
        .header("x-version", format!("{:?}", req.version()));

    let (content_type, body) = if let Some(number) = path.strip_prefix("/echo/") {
        // Answers come back out of order.
        let wait = number.parse::<u64>().unwrap() * 7 % 40;
        tokio::time::sleep(Duration::from_millis(wait)).await;
        (
            "text/plain",
            Full::new(Bytes::from(number.to_owned())).boxed_unsync(),
        )
    } else if path == "/body" {
        let sent = req.into_body().collect().await.unwrap().to_bytes();
        ("application/json", Full::new(sent).boxed_unsync())
    } else if path == "/sse" {
        ("text/event-stream", two_parts(second_part))
    } else {
        ("application/octet-stream", two_parts(second_part))
    };

    Ok(response
        .header("content-type", content_type)
        .body(body)
        .unwrap())
}

fn two_parts(second_part: Arc<Semaphore>) -> OriginBody {
    let parts = stream::unfold(0, move |sent| {
        let second_part = second_part.clone();
        async move {
            let part = match sent {
                0 => "data: one\n\n",
                1 => {
                    second_part.acquire().await.unwrap().forget();
                    "data: two\n\n"
                }
                _ => return None,
            };
            let frame = Ok::<_, Infallible>(Frame::data(Bytes::from(part)));
            Some((frame, sent + 1))
        }
    });

    StreamBody::new(parts).boxed_unsync()
}
