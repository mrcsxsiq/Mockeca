//! What can be changed while the proxy runs.

mod common;

use common::{Bench, authority};
use hyper::Version;
use mockeca_core::{
    hosts::HostAction,
    project::Project,
    proxy::{Event, HostSource},
};
use tokio::net::TcpStream;

#[tokio::test]
async fn it_moves_to_another_port_and_leaves_the_old_one() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let old = bench.running.address();

    let new = bench.running.move_to(0).await.unwrap();

    assert_ne!(new, old.port());
    assert_eq!(bench.running.address().port(), new);
    let answer = bench.send("GET", "/", "").await.unwrap().unwrap();
    assert_eq!(answer.status(), 201);
    assert!(TcpStream::connect(old).await.is_err());
}

#[tokio::test]
async fn a_port_that_is_taken_leaves_it_where_it_is() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let old = bench.running.address();

    let moved = bench
        .running
        .move_to(taken.local_addr().unwrap().port())
        .await;

    assert!(moved.is_err());
    assert_eq!(bench.running.address(), old);
    let answer = bench.send("GET", "/", "").await.unwrap().unwrap();
    assert_eq!(answer.status(), 201);
}

#[tokio::test]
async fn without_http2_both_sides_speak_http1() {
    for (on, app, server) in [
        (true, Version::HTTP_2, "HTTP/2.0"),
        (false, Version::HTTP_11, "HTTP/1.1"),
    ] {
        let bench = Bench::start("localhost", HostAction::Read).await;
        bench.running.set_http2(on);

        let answer = bench.send("GET", "/", "").await.unwrap().unwrap();

        assert_eq!(answer.version(), app, "{on}");
        assert_eq!(answer.headers()["x-version"], server, "{on}");
    }
}

/// The id of the next request read.
async fn asked(bench: &mut Bench) -> u64 {
    loop {
        if let Event::Request { id, .. } = bench.next().await {
            return id;
        }
    }
}

#[tokio::test]
async fn only_as_many_exchanges_as_chosen_are_remembered() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.send("GET", "/first", "").await.unwrap().unwrap();
    let first = asked(&mut bench).await;
    bench.done().await;
    assert!(bench.running.record(first).is_some());

    bench.running.set_kept(1);
    bench.send("GET", "/second", "").await.unwrap().unwrap();
    let second = asked(&mut bench).await;
    bench.done().await;

    assert!(bench.running.record(first).is_none());
    assert!(bench.running.record(second).is_some());
}

#[tokio::test]
async fn each_listed_host_says_why_and_can_be_taken_off() {
    let bench = Bench::start("*.Shop.example", HostAction::Read).await;
    let running = &bench.running;

    running.set_user_hosts(
        vec![
            ("ads.example.net".into(), HostAction::Block),
            ("*.apple.com".into(), HostAction::Read),
        ],
        vec!["*.googleapis.com".into()],
    );

    let rules: Vec<_> = running
        .host_rules()
        .into_iter()
        .map(|rule| (rule.pattern, rule.action, rule.source))
        .collect();
    assert_eq!(
        rules,
        [
            ("*.apple.com".into(), HostAction::Read, HostSource::Default),
            (
                "*.shop.example".into(),
                HostAction::Read,
                HostSource::Default
            ),
            (
                "ads.example.net".into(),
                HostAction::Block,
                HostSource::User
            ),
        ]
    );
}

#[tokio::test]
async fn a_host_of_the_project_is_changed_in_its_file() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let name = format!("mockeca-settings-{}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&folder);
    let mut project = Project::default();
    project.set_host("api.shop.example", Some(HostAction::Read));
    project.save(&folder).unwrap();
    bench.running.set_project(project, folder.clone());

    bench
        .running
        .set_project_host("API.shop.example", Some(HostAction::Block))
        .unwrap();

    let read = Project::load(&folder).unwrap();
    assert_eq!(read.settings.hosts.len(), 1);
    assert_eq!(read.settings.hosts[0].action, HostAction::Block);
    let first = &bench.running.host_rules()[0];
    assert_eq!(
        (first.action, first.source),
        (HostAction::Block, HostSource::Project)
    );

    bench
        .running
        .set_project_host("api.shop.example", None)
        .unwrap();
    assert!(Project::load(&folder).unwrap().settings.hosts.is_empty());
    assert!(
        bench
            .running
            .host_rules()
            .iter()
            .all(|rule| rule.source != HostSource::Project)
    );
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn another_authority_signs_the_connections_made_from_then_on() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let url = bench.https("localhost", "/");
    let old = bench.client(bench.proxy_ca.clone());
    assert!(old.get(&url).send().await.is_ok());
    let before = bench.running.certificate_pem();

    let another = authority();
    let root = another.certificate_der().clone();
    bench.running.set_authority(another);

    assert_ne!(bench.running.certificate_pem(), before);
    assert!(bench.client(root).get(&url).send().await.is_ok());
    let refused = bench.client(bench.proxy_ca.clone()).get(&url).send().await;
    assert!(refused.is_err());
}
