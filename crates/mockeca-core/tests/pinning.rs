//! An app that does not accept the certificate it is shown is noticed.

mod common;

use std::{net::SocketAddr, sync::Arc};

use common::{Bench, SOON};
use mockeca_core::{hosts::HostAction, proxy::Event};
use rustls_pki_types::{CertificateDer, ServerName};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs},
};

/// Completes the handshake through the proxy and leaves, as an app does that compares the
/// certificate with its pin afterwards.
async fn handshake_and_leave(
    proxy: SocketAddr,
    host: &str,
    port: u16,
    root: CertificateDer<'static>,
) {
    let mut tcp = TcpStream::connect(proxy).await.unwrap();
    let connect = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    tcp.write_all(connect.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        answer.push(tcp.read_u8().await.unwrap());
    }

    let mut roots = RootCertStore::empty();
    roots.add(root).unwrap();
    let provider = Arc::new(aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_owned()).unwrap();
    let mut tls = TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .unwrap();
    tls.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_leaves_in_silence_is_noticed_the_second_time() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let proxy = bench.running.address();
    let port = bench.origin.port();

    handshake_and_leave(proxy, "localhost", port, bench.proxy_ca.clone()).await;
    // Once says nothing.
    assert!(timeout(SOON / 20, bench.next()).await.is_err());

    handshake_and_leave(proxy, "localhost", port, bench.proxy_ca.clone()).await;
    assert_eq!(
        bench.next().await,
        Event::Refused {
            host: "localhost".to_owned(),
            from: None,
            via: proxy.port(),
            trusted: false,
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spare_connection_to_a_host_that_works_says_nothing() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let proxy = bench.running.address();
    let url = format!("https://localhost:{}/users", bench.origin.port());
    let answered = bench.client(bench.proxy_ca.clone()).get(&url).send().await;
    assert!(answered.is_ok(), "{answered:?}");
    while !matches!(bench.next().await, Event::Response { .. }) {}

    for _ in 0..3 {
        handshake_and_leave(
            proxy,
            "localhost",
            bench.origin.port(),
            bench.proxy_ca.clone(),
        )
        .await;
    }

    while let Ok(event) = timeout(SOON / 20, bench.next()).await {
        assert!(!matches!(event, Event::Refused { .. }), "{event:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_refuses_the_certificate_is_told_apart() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;

    // Trusting only the server's own authority is what pinning it looks like from here.
    let url = format!("https://localhost:{}/users", bench.origin.port());
    let refused = bench.client(bench.origin_ca.clone()).get(&url).send().await;
    assert!(refused.is_err());

    assert_eq!(
        bench.next().await,
        Event::Refused {
            host: "localhost".to_owned(),
            from: None,
            via: bench.running.address().port(),
            trusted: false,
        }
    );

    // Once a request came through, the certificate is known to be trusted there.
    let accepted = bench.client(bench.proxy_ca.clone()).get(&url).send().await;
    assert!(accepted.is_ok(), "{accepted:?}");
    let refused = bench.client(bench.origin_ca.clone()).get(&url).send().await;
    assert!(refused.is_err());
    loop {
        if let Event::Refused { trusted, .. } = bench.next().await {
            assert!(trusted);
            break;
        }
    }

    // Passed through, the host reaches the client with the server's certificate.
    bench.running.set_host("localhost", HostAction::PassThrough);
    let through = bench.client(bench.origin_ca.clone()).get(&url).send().await;
    assert!(through.is_ok(), "{through:?}");
}
