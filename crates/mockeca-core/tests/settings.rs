//! What can be changed while the proxy runs.

mod common;

use common::Bench;
use hyper::Version;
use mockeca_core::{hosts::HostAction, proxy::Event};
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
