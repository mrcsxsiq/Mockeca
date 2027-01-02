//! What a device has of its own: its network and how much of it is read.

mod common;

use std::time::{Duration, Instant};

use common::{Bench, SOON};
use mockeca_core::{
    hosts::HostAction,
    proxy::{By, DeviceId, DeviceSettings, Event, NetworkProfile},
};
use tokio::time::timeout;

/// This Mac, as the proxy of the bench sees the client.
fn this_mac(bench: &Bench) -> DeviceId {
    DeviceId::Local(bench.running.address().port())
}

fn set(bench: &Bench, change: impl FnOnce(&mut DeviceSettings)) {
    let mut settings = DeviceSettings::default();
    change(&mut settings);
    assert!(bench.running.set_device(this_mac(bench), settings));
}

async fn get(bench: &Bench, path: &str) -> reqwest::Result<reqwest::Response> {
    let url = format!("https://localhost:{}{path}", bench.origin.port());
    bench.client(bench.proxy_ca.clone()).get(url).send().await
}

async fn answer(bench: &Bench, path: &str) -> Option<String> {
    get(bench, path).await.ok()?.text().await.ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_internet_nothing_reaches_the_server() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    set(&bench, |settings| {
        settings.network = NetworkProfile::Offline
    });

    assert_eq!(answer(&bench, "/users").await, None);

    assert_eq!(bench.calls(), 0);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    let dropped = loop {
        match bench.next().await {
            Event::Log { .. } => {}
            other => break other,
        }
    };
    assert_eq!(
        dropped,
        Event::Dropped {
            id: 1,
            by: By::Network(NetworkProfile::Offline)
        }
    );
    // A host that is not read does not pass either.
    bench.running.set_host("localhost", HostAction::PassThrough);
    assert_eq!(answer(&bench, "/users").await, None);
    assert_eq!(bench.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unstable_network_loses_one_request_in_five() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    set(&bench, |settings| {
        settings.network = NetworkProfile::Unstable
    });

    let mut arrived = Vec::new();
    for _ in 0..5 {
        arrived.push(answer(&bench, "/users").await.is_some());
    }

    assert_eq!(arrived, [true, true, true, true, false]);
    assert_eq!(bench.calls(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_network_makes_the_app_wait() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    set(&bench, |settings| settings.network = NetworkProfile::ThreeG);

    let started = Instant::now();
    assert!(answer(&bench, "/users").await.is_some());

    assert!(started.elapsed() >= Duration::from_millis(300));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_is_not_captured_goes_through_unseen() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    set(&bench, |settings| settings.captured = false);

    // The client sees the certificate of the server: nothing was opened.
    let url = format!("https://localhost:{}/users", bench.origin.port());
    let answered = bench.client(bench.origin_ca.clone()).get(url).send().await;

    assert!(answered.is_ok(), "{answered:?}");
    assert!(timeout(SOON / 20, bench.next()).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_listed_hosts_hides_the_others() {
    let mut bench = Bench::start("other.test", HostAction::Read).await;
    let url = format!("https://localhost:{}/users", bench.origin.port());
    set(&bench, |settings| settings.only_listed_hosts = true);

    let answered = bench.client(bench.origin_ca.clone()).get(&url).send().await;
    assert!(answered.is_ok(), "{answered:?}");
    assert!(timeout(SOON / 20, bench.next()).await.is_err());

    set(&bench, |_| {});
    let answered = bench.client(bench.origin_ca.clone()).get(&url).send().await;
    assert!(answered.is_ok(), "{answered:?}");
    assert!(matches!(
        bench.next().await,
        Event::PassedThrough { listed: false, .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scenario_the_project_does_not_have_is_not_taken() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let device = this_mac(&bench);
    let settings = DeviceSettings {
        scenario: Some("Nowhere".to_owned()),
        network: NetworkProfile::FourG,
        ..DeviceSettings::default()
    };

    assert!(!bench.running.set_device(device, settings));
    assert_eq!(
        bench.running.device_settings(device),
        DeviceSettings::default()
    );
}
