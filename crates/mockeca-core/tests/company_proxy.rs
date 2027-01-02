//! Behind the proxy of a company, the servers are reached through it (SPEC section 12).

mod common;

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use common::{Bench, SOON, tunnel};
use futures_util::StreamExt;
use hudsucker::tokio_tungstenite::{
    Connector, client_async_tls_with_config,
    tungstenite::{Message, client::IntoClientRequest},
};
use mockeca_core::{hosts::HostAction, proxy::CompanyProxy};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_rustls::rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs};

/// A name only the company proxy can find.
const FAR: &str = "api.shop.test";

/// The first line of each request a company proxy received.
#[derive(Clone)]
struct Company {
    address: SocketAddr,
    received: Arc<Mutex<Vec<String>>>,
}

impl Company {
    /// A proxy that carries every tunnel to `server`, whatever the name asked for, and answers
    /// itself what is sent to it whole.
    async fn before(server: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let company = Self {
            address: listener.local_addr().unwrap(),
            received: Arc::default(),
        };
        let received = company.received.clone();
        tokio::spawn(async move {
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                tokio::spawn(serve(socket, server, received.clone()));
            }
        });
        company
    }

    fn set_on(&self, bench: &Bench) {
        let proxy: CompanyProxy = self.address.to_string().parse().unwrap();
        bench.running.set_company_proxy(Some(proxy));
    }

    fn received(&self) -> Vec<String> {
        self.received.lock().unwrap().clone()
    }
}

async fn serve(mut socket: TcpStream, server: SocketAddr, received: Arc<Mutex<Vec<String>>>) {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let Ok(byte) = socket.read_u8().await else {
            return;
        };
        request.push(byte);
    }
    let text = String::from_utf8_lossy(&request);
    let line = text.lines().next().unwrap_or_default().to_owned();
    received.lock().unwrap().push(line.clone());
    if line.starts_with("CONNECT ") {
        let mut server = TcpStream::connect(server).await.unwrap();
        socket
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .unwrap();
        let _ = copy_bidirectional(&mut socket, &mut server).await;
    } else {
        let answer = "HTTP/1.1 200 OK\r\ncontent-length: 16\r\n\r\nfrom the company";
        socket.write_all(answer.as_bytes()).await.unwrap();
    }
}

async fn bench(listed: &str) -> (Bench, Company) {
    let bench = Bench::start_for(FAR, listed, HostAction::Read).await;
    let company = Company::before(bench.origin).await;
    company.set_on(&bench);
    (bench, company)
}

#[tokio::test]
async fn a_read_host_is_reached_through_it() {
    let (bench, company) = bench(FAR).await;
    let client = bench.client(bench.proxy_ca.clone());

    let answer = client.post(bench.https(FAR, "/orders")).body("one").send();
    let answer = answer.await.unwrap();

    assert_eq!(answer.status(), 201);
    assert_eq!(answer.text().await.unwrap(), "one");
    let connect = format!("CONNECT {FAR}:{} HTTP/1.1", bench.origin.port());
    assert_eq!(company.received(), [connect]);
}

#[tokio::test]
async fn a_host_that_is_not_read_goes_through_it_too() {
    let (bench, company) = bench("another.test").await;
    let connect = format!("CONNECT {FAR}:{} HTTP/1.1", bench.origin.port());

    for paused in [false, true] {
        bench.running.set_paused(paused);
        // The app sees the certificate of the server: the tunnel is not looked into.
        let client = bench.client(bench.origin_ca.clone());
        let answer = client.get(bench.https(FAR, "/")).send().await.unwrap();
        assert_eq!(answer.status(), 201);
    }

    assert_eq!(company.received(), [connect.clone(), connect]);
}

#[tokio::test]
async fn a_request_without_tls_is_sent_to_it_whole() {
    let (bench, company) = bench(FAR).await;
    let client = bench.client(bench.proxy_ca.clone());

    let answer = client.get(format!("http://{FAR}/plain?page=2")).send();
    let answer = answer.await.unwrap();

    assert_eq!(answer.text().await.unwrap(), "from the company");
    assert_eq!(
        company.received(),
        [format!("GET http://{FAR}/plain?page=2 HTTP/1.1")]
    );
}

#[tokio::test]
async fn a_websocket_goes_through_it() {
    let (bench, company) = bench(FAR).await;
    let authority = format!("{FAR}:{}", bench.origin.port());
    let stream = tunnel(&bench, &authority).await.unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(bench.proxy_ca.clone()).unwrap();
    let tls = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let request = format!("wss://{authority}/chat")
        .into_client_request()
        .unwrap();
    let connector = Some(Connector::Rustls(Arc::new(tls)));

    let (mut socket, _) = client_async_tls_with_config(request, stream, None, connector)
        .await
        .unwrap();
    let hello = timeout(SOON, socket.next()).await.unwrap().unwrap();

    assert_eq!(hello.unwrap(), Message::text("hello"));
    assert_eq!(
        company.received(),
        [format!("CONNECT {authority} HTTP/1.1")]
    );
}

#[tokio::test]
async fn what_is_on_this_mac_is_not_sent_to_it() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let company = Company::before(bench.origin).await;
    company.set_on(&bench);

    let answer = bench.send("GET", "/", "").await.unwrap().unwrap();

    assert_eq!(answer.status(), 201);
    assert!(company.received().is_empty());
}

#[tokio::test]
async fn a_proxy_that_cannot_be_reached_is_told_to_the_app() {
    let bench = Bench::start_for(FAR, FAR, HostAction::Read).await;
    // A port nothing listens on.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy: CompanyProxy = closed.local_addr().unwrap().to_string().parse().unwrap();
    drop(closed);
    bench.running.set_company_proxy(Some(proxy));
    let client = bench.client(bench.proxy_ca.clone());

    let answer = client.get(bench.https(FAR, "/")).send().await.unwrap();

    assert_eq!(answer.status(), 502);
    assert_eq!(bench.calls(), 0);
}
