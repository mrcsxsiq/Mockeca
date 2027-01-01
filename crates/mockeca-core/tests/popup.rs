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
        status: None,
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

/// Holds the answer of the server, decides on it, and returns what the app got.
async fn decide_on_the_answer(
    bench: &mut Bench,
    decision: Decision,
) -> reqwest::Result<reqwest::Response> {
    let mut stop = common::breakpoint("POST", "/payments");
    stop.side = Side::Response;
    bench.running.set_breakpoint(stop, true);
    let sent = bench.send("POST", "/payments", ORDER);
    let (id, side) = held(bench).await;
    assert_eq!(side, Side::Response);
    let waiting = bench.running.record(id).unwrap().held.unwrap();
    assert_eq!(waiting.status, 201);
    assert_eq!(waiting.message.text(), Text::Text(ORDER.to_owned()));
    assert!(bench.running.decide(id, decision));
    let answer = sent.await.unwrap();
    assert!(bench.running.record(id).unwrap().held.is_none());
    answer
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edited_answer_is_what_the_app_gets() {
    let mut bench = bench().await;
    let changes = Changes {
        status: Some(409),
        headers: Some(vec![("x-mine".to_owned(), "yes".to_owned())]),
        body: Some(r#"{"paid": "total {{body.amount}}"}"#.to_owned()),
        ..Changes::default()
    };
    let response = decide_on_the_answer(&mut bench, Decision::Change(Box::new(changes)))
        .await
        .unwrap();

    assert_eq!(response.status().as_u16(), 409);
    assert_eq!(response.headers()["x-mine"], "yes");
    assert_eq!(response.headers()["x-mockeca"], "breakpoint");
    // Its dynamic values are those of the request.
    let text = response.text().await.unwrap();
    assert!(text.starts_with(r#"{"paid": "total 58.9"#), "{text}");
    // The inspector still has what the server sent.
    let record = bench.running.record(1).unwrap();
    assert_eq!(record.server.unwrap().status, 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_with_nothing_changed_is_the_one_of_the_server() {
    let mut bench = bench().await;
    let response = decide_on_the_answer(&mut bench, Decision::Change(Box::default()))
        .await
        .unwrap();
    assert!(!response.headers().contains_key("x-mockeca"));
    assert_eq!(response.text().await.unwrap(), ORDER);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_can_be_swapped_for_a_mock_or_aborted() {
    let mut bench = bench().await;
    let chosen = Box::new(mock("declined", 402, "{}"));
    let response = decide_on_the_answer(&mut bench, Decision::Mock(chosen))
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 402);
    assert_eq!(bench.calls(), 1);

    let mut bench = common::Bench::start("localhost", HostAction::Read).await;
    assert!(failed(decide_on_the_answer(&mut bench, Decision::Abort).await).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_request_blocks_no_other() {
    let mut bench = bench().await;
    bench.stop_at("POST", "/payments");
    // One client: the two share a connection.
    let client = bench.client(bench.proxy_ca.clone());
    let url = bench.https("localhost", "/payments");
    let send = |body: &'static str| {
        let request = client.post(&url);
        tokio::spawn(request.body(body).send())
    };
    let first = send("first");
    let (first_id, _) = held(&mut bench).await;
    let second = send("second");
    let (second_id, _) = held(&mut bench).await;
    let free = send_to(&client, bench.https("localhost", "/free"));
    assert_eq!(free.await.unwrap().unwrap().text().await.unwrap(), "");

    // The newest goes first, while the oldest still waits.
    bench.running.decide(second_id, Decision::Continue);
    let second = second.await.unwrap().unwrap();
    assert_eq!(second.text().await.unwrap(), "second");
    bench.running.decide(first_id, Decision::Continue);
    let first = first.await.unwrap().unwrap();
    assert_eq!(first.text().await.unwrap(), "first");
}

fn send_to(
    client: &reqwest::Client,
    url: String,
) -> tokio::task::JoinHandle<reqwest::Result<reqwest::Response>> {
    tokio::spawn(client.get(url).send())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_response_can_be_picked_for_the_next_try_of_an_app_that_gave_up() {
    let mut bench = bench().await;
    bench.stop_at("POST", "/payments");
    let sent = bench.send("POST", "/payments", ORDER);
    let (id, _) = held(&mut bench).await;
    sent.abort();
    while !matches!(bench.next().await, Event::GaveUp { .. }) {}

    assert!(bench.running.answer_next(id, mock("declined", 402, "{}")));
    assert!(!bench.running.answer_next(999, mock("declined", 402, "{}")));

    // The next try is not stopped: it was already decided.
    let response = bench.send("POST", "/payments", ORDER).await.unwrap();
    assert_eq!(response.unwrap().status().as_u16(), 402);
    assert_eq!(bench.calls(), 0);

    // And only that one.
    let again = bench.send("POST", "/payments", ORDER);
    let (id, _) = held(&mut bench).await;
    bench.running.decide(id, Decision::Continue);
    assert_eq!(again.await.unwrap().unwrap().status().as_u16(), 201);
}
