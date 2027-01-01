//! What can be decided about a held request (SPEC section 6).

mod common;

use common::{Bench, failed};
use mockeca_core::{
    capture::Text,
    hosts::HostAction,
    project::{Failure, Mock, MockBody},
    proxy::{Changes, Decision, Event, Side},
};

const ORDER: &str = r#"{"amount": 58.90}"#;

async fn bench() -> Bench {
    Bench::start("localhost", HostAction::Read).await
}

/// The id of the next request held, and where.
async fn held(bench: &mut Bench) -> (u64, Side) {
    loop {
        if let Event::Held { id, side, .. } = bench.next().await {
            return (id, side);
        }
    }
}

fn mock(id: &str, status: u16, body: &str) -> Mock {
    Mock {
        id: id.to_owned(),
        name: "Card declined".to_owned(),
        status: Some(status),
        delay_ms: 0,
        headers: vec![("x-source".to_owned(), "popup".to_owned())],
        body: Some(MockBody::Text {
            text: body.to_owned(),
        }),
        failure: None,
    }
}

/// Holds a `POST`, decides on it, and returns what the app got.
async fn decide(bench: &mut Bench, decision: Decision) -> reqwest::Result<reqwest::Response> {
    bench.stop_at("POST", "/payments");
    let sent = bench.send("POST", "/payments", ORDER);
    let (id, _) = held(bench).await;
    let text = bench.running.record(id).unwrap().request.text();
    assert_eq!(text, Text::Text(ORDER.to_owned()), "the popup shows it");
    assert!(bench.running.decide(id, decision));
    sent.await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_edited_goes_to_the_server() {
    let mut bench = bench().await;
    let changes = Changes {
        method: Some("PUT".to_owned()),
        target: Some("/payments/7?retry=1".to_owned()),
        headers: Some(vec![
            ("x-mine".to_owned(), "yes".to_owned()),
            // What frames the body is not typed.
            ("content-length".to_owned(), "1".to_owned()),
        ]),
        body: Some(r#"{"amount": 1}"#.to_owned()),
        stop_response: None,
    };
    let response = decide(&mut bench, Decision::Change(Box::new(changes)))
        .await
        .unwrap();

    // The server of the test echoes what it receives.
    assert_eq!(response.status().as_u16(), 201);
    assert_eq!(response.text().await.unwrap(), r#"{"amount": 1}"#);
    let record = bench.running.record(1).unwrap();
    assert_eq!(
        record.request.text(),
        Text::Text(r#"{"amount": 1}"#.to_owned())
    );
    assert!(record.request.headers.contains_key("x-mine"));
    assert_eq!(record.request.headers["content-length"], "13");
    // The row and the next call are about what the app asked.
    assert_eq!(record.method.as_str(), "POST");
    assert!(record.url.ends_with("/payments"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_with_nothing_changed_goes_byte_for_byte() {
    let mut bench = bench().await;
    let response = decide(&mut bench, Decision::Change(Box::default()))
        .await
        .unwrap();
    assert_eq!(response.text().await.unwrap(), ORDER);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_can_stop_again_at_the_response() {
    let mut bench = bench().await;
    bench.stop_at("POST", "/payments");
    let sent = bench.send("POST", "/payments", ORDER);
    let (id, _) = held(&mut bench).await;
    let changes = Changes {
        stop_response: Some(true),
        ..Changes::default()
    };
    bench
        .running
        .decide(id, Decision::Change(Box::new(changes)));

    assert_eq!(held(&mut bench).await, (id, Side::Response));
    assert_eq!(bench.calls(), 1);
    bench.running.decide(id, Decision::Continue);
    assert_eq!(sent.await.unwrap().unwrap().text().await.unwrap(), ORDER);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_chosen_there_answers_without_the_server() {
    let mut bench = bench().await;
    let chosen = Box::new(mock("declined", 402, r#"{"reason": "funds"}"#));
    let response = decide(&mut bench, Decision::Mock(chosen)).await.unwrap();

    assert_eq!(response.status().as_u16(), 402);
    assert_eq!(response.headers()["x-source"], "popup");
    assert_eq!(response.headers()["x-mockeca"], "Card declined");
    assert_eq!(response.text().await.unwrap(), r#"{"reason": "funds"}"#);
    assert_eq!(bench.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_response_typed_there_says_it_came_from_the_popup() {
    let mut bench = bench().await;
    let typed = Box::new(mock("", 422, "{}"));
    let response = decide(&mut bench, Decision::Mock(typed)).await.unwrap();

    assert_eq!(response.status().as_u16(), 422);
    assert_eq!(response.headers()["x-mockeca"], "breakpoint");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_aborted_request_is_a_network_error() {
    let mut bench = bench().await;
    assert!(failed(decide(&mut bench, Decision::Abort).await).await);
    assert_eq!(bench.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_with_no_connection_drops_it() {
    let mut bench = bench().await;
    let mut none = mock("offline", 200, "{}");
    none.failure = Some(Failure::NoConnection);
    let answer = decide(&mut bench, Decision::Mock(Box::new(none))).await;
    assert!(failed(answer).await);
    assert_eq!(bench.calls(), 0);
}
