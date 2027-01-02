//! How long the proxy adds to a request (PLAN, "Performance"). It depends on the machine, so it
//! runs when asked for:
//! `cargo test --release -p mockeca-core --test performance -- --ignored --nocapture`

mod common;

use std::time::{Duration, Instant};

use common::Bench;
use mockeca_core::hosts::HostAction;

const REQUESTS: usize = 300;
const LIMIT: Duration = Duration::from_millis(5);

/// The middle time of `REQUESTS` requests, each made by `send`.
async fn median(send: impl AsyncFn()) -> Duration {
    let mut times = Vec::with_capacity(REQUESTS);
    for _ in 0..REQUESTS {
        let start = Instant::now();
        send().await;
        times.push(start.elapsed());
    }
    times.sort();
    times[REQUESTS / 2]
}

/// With a connection kept between requests, and with one made for each.
async fn times(client: impl Fn() -> reqwest::Client, url: &str) -> [Duration; 2] {
    let kept = client();
    let get = async |client: &reqwest::Client| {
        let answer = client.get(url).send().await.unwrap();
        assert_eq!(answer.status(), 201);
        answer.bytes().await.unwrap();
    };
    // The first request of a host makes its certificate.
    get(&kept).await;
    [
        median(async || get(&kept).await).await,
        median(async || get(&client()).await).await,
    ]
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "depends on the machine"]
async fn the_proxy_adds_less_than_5_ms_to_a_request() {
    for (what, pattern, action) in [
        ("passed through", "nothing.example", HostAction::Read),
        ("read", "localhost", HostAction::Read),
    ] {
        let bench = Bench::start(pattern, action).await;
        let url = bench.https("localhost", "/");
        let root = match what {
            "read" => bench.proxy_ca.clone(),
            _ => bench.origin_ca.clone(),
        };
        let direct = || {
            reqwest::Client::builder()
                .no_proxy()
                .tls_certs_only([reqwest::Certificate::from_der(&bench.origin_ca).unwrap()])
                .build()
                .unwrap()
        };

        let without = times(direct, &url).await;
        let with = times(|| bench.client(root.clone()), &url).await;

        for (connection, (without, with)) in ["kept", "new"].iter().zip(without.iter().zip(with)) {
            let added = with.saturating_sub(*without);
            println!(
                "{what}, connection {connection}: {without:?} direct, {with:?} through, {added:?} added"
            );
            assert!(added < LIMIT, "{what}, {connection}: {added:?}");
        }
    }
}
