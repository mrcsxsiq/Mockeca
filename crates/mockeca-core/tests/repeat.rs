//! "Repeat request": what was captured goes again, through the proxy (SPEC section 7).

mod common;

use common::Bench;
use mockeca_core::{
    capture::Record,
    hosts::HostAction,
    proxy::{CannotRepeat, Decision, Event, Side},
};

/// The record of the exchange `id` once its answer is all there.
async fn whole(bench: &mut Bench, id: u64) -> Record {
    loop {
        if let Event::Done { id: done, .. } = bench.done().await
            && done == id
        {
            return bench.running.record(id).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_goes_again_as_it_was() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let sent = bench.send("POST", "/pay?n=1", r#"{"total": 8.90}"#);
    sent.await.unwrap().unwrap().text().await.unwrap();
    let first = whole(&mut bench, 1).await;

    tokio::spawn(bench.running.repeat(1).unwrap());
    let second = whole(&mut bench, 2).await;

    assert_eq!(bench.calls(), 2);
    assert_eq!((second.method, second.url), (first.method, first.url));
    assert_eq!(second.request.body, first.request.body);
    let answer = second.response.unwrap();
    assert_eq!(answer.status, 201);
    assert_eq!(answer.message.body, first.response.unwrap().message.body);

    bench.running.forget(1);
    assert!(bench.running.record(1).is_none());
    assert_eq!(bench.running.repeat(1).err(), Some(CannotRepeat::Gone));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_request_stops_at_the_breakpoints_too() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let sent = bench.send("GET", "/orders", "");
    sent.await.unwrap().unwrap().text().await.unwrap();
    whole(&mut bench, 1).await;
    bench.stop_at("GET", "/orders");

    let repeated = tokio::spawn(bench.running.repeat(1).unwrap());
    loop {
        if let Event::Held { id, side, .. } = bench.next().await {
            assert_eq!((id, side), (2, Side::Request));
            break;
        }
    }
    let answer = Decision::Answer {
        status: 418,
        body: "typed".to_owned(),
    };
    assert!(bench.running.decide(2, answer));
    repeated.await.unwrap();

    assert_eq!(bench.calls(), 1);
    assert_eq!(
        bench.running.record(2).unwrap().response.unwrap().status,
        418
    );
}
