//! An app that does not accept the certificate it is shown is noticed.

mod common;

use common::Bench;
use mockeca_core::{hosts::HostAction, proxy::Event};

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
