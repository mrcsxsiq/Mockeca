//! What the engine remembers of each exchange, for the inspector (SPEC section 7).

mod common;

use std::{collections::BTreeMap, path::PathBuf};

use common::Bench;
use mockeca_core::{
    capture::{PhaseKind, Record, Text},
    hosts::HostAction,
    project::{
        Action, Condition, Endpoint, Field, Join, Match, Mock, MockBody, Op, Project, Respond,
        Rule, Stops, VERSION,
    },
    proxy::{Decision, Event},
};

const SENT: &str = r#"{"amount": 8.90}"#;

async fn bench(project: Project) -> Bench {
    let bench = Bench::start("localhost", HostAction::Read).await;
    bench.running.set_project(project, PathBuf::new());
    bench
}

/// One exchange from the start to the end, and what is remembered of it.
async fn exchange(bench: &mut Bench, id: u64, path: &str) -> Record {
    let response = bench.send("POST", path, SENT).await.unwrap().unwrap();
    response.bytes().await.unwrap();
    bench.done().await;
    bench.running.record(id).unwrap()
}

fn kinds(record: &Record) -> Vec<PhaseKind> {
    record.phases().iter().map(|phase| phase.kind).collect()
}

fn endpoint(respond: Respond) -> Endpoint {
    Endpoint {
        version: VERSION,
        method: "POST".to_owned(),
        host: None,
        path: "/mocked".to_owned(),
        matching: Match::Path,
        respond,
        breakpoint: Stops::default(),
        mocks: vec![Mock {
            id: "ready".to_owned(),
            name: "Ready".to_owned(),
            status: Some(202),
            delay_ms: 0,
            headers: vec![("x-kind".to_owned(), "made".to_owned())],
            body: Some(MockBody::Text {
                text: "[1]".to_owned(),
            }),
            failure: None,
        }],
    }
}

fn status_rule(path: &str) -> Rule {
    Rule {
        id: "busy".to_owned(),
        name: "Busy".to_owned(),
        enabled: true,
        method: None,
        path: path.to_owned(),
        conditions: vec![Condition {
            join: Join::And,
            field: Field::Status,
            name: None,
            op: Op::Is,
            value: "201".to_owned(),
        }],
        actions: vec![Action::SetStatus { status: 503 }],
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forwarded_request_keeps_both_sides_and_its_times() {
    let mut bench = bench(Project::default()).await;

    let first = exchange(&mut bench, 1, "/orders?page=2").await;

    assert_eq!(first.method, "POST");
    assert!(first.url.starts_with("https://localhost:"), "{}", first.url);
    assert!(first.url.ends_with("/orders?page=2"), "{}", first.url);
    assert_eq!(first.request.text(), Text::Text(SENT.to_owned()));
    assert_eq!(first.request.body.size, SENT.len() as u64);
    let answer = first.response.as_ref().unwrap();
    assert_eq!(answer.status, 201);
    assert_eq!(answer.message.text(), Text::Text(SENT.to_owned()));
    assert!(first.server.is_none());
    assert!(first.protocol.as_deref().unwrap().ends_with("TLS 1.3"));
    assert!(first.server_ip.unwrap().is_loopback());
    use PhaseKind::{Connect, Dns, Download, Send, Tls, Wait};
    assert_eq!(kinds(&first), [Dns, Connect, Tls, Send, Wait, Download]);

    // The connection is still open: nothing is opened for the next one.
    let second = exchange(&mut bench, 2, "/orders").await;
    assert_eq!(kinds(&second), [Send, Wait, Download]);
    assert_eq!(second.protocol, first.protocol);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_with_no_body_takes_no_time_to_send() {
    let mut bench = bench(Project::default()).await;

    let response = bench.send("GET", "/orders", "").await.unwrap().unwrap();
    response.bytes().await.unwrap();
    bench.done().await;
    let record = bench.running.record(1).unwrap();

    assert_eq!(record.request.text(), Text::Empty);
    assert_eq!(record.request.body.size, 0);
    let phases = record.phases();
    let send = phases.iter().find(|phase| phase.kind == PhaseKind::Send);
    assert!(send.unwrap().length.is_zero(), "{phases:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_keeps_what_was_sent_to_it_and_what_it_answered() {
    let mocked = endpoint(Respond::Fixed {
        answer: "ready".to_owned(),
        delay_ms: 20,
        once: false,
    });
    let mut bench = bench(Project {
        endpoints: BTreeMap::from([("mocked".to_owned(), mocked)]),
        ..Project::default()
    })
    .await;

    let record = exchange(&mut bench, 1, "/mocked").await;

    assert_eq!(record.request.text(), Text::Text(SENT.to_owned()));
    let answer = record.response.as_ref().unwrap();
    assert_eq!(answer.status, 202);
    assert_eq!(answer.message.text(), Text::Text("[1]".to_owned()));
    let headers = answer.message.header_list();
    assert!(headers.contains(&("x-kind".to_owned(), "made".to_owned())));
    assert!(record.server.is_none());
    assert_eq!(record.protocol, None);
    assert_eq!(kinds(&record), [PhaseKind::Mockeca, PhaseKind::Delay]);
    assert_eq!(bench.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_server_sent_is_kept_when_the_app_gets_something_else() {
    let mut bench = bench(Project {
        rules: vec![status_rule("/busy"), status_rule("/never")],
        ..Project::default()
    })
    .await;

    let changed = exchange(&mut bench, 1, "/busy").await;
    let server = changed.server.as_ref().unwrap();
    assert_eq!(
        (server.status, changed.response.unwrap().status),
        (201, 503)
    );
    assert_eq!(server.message.text(), Text::Text(SENT.to_owned()));

    // A rule that could have changed it and did not leaves no other side.
    let other = exchange(&mut bench, 2, "/other").await;
    assert!(other.server.is_none());

    // The same for what is replaced at the popup.
    bench.stop_at("POST", "/typed");
    let request = bench.send("POST", "/typed", SENT);
    loop {
        if matches!(bench.next().await, Event::Held { id: 3, .. }) {
            break;
        }
    }
    let typed = Decision::Answer {
        status: 418,
        body: "{}".to_owned(),
    };
    assert!(bench.running.decide(3, typed));
    request.await.unwrap().unwrap().bytes().await.unwrap();
    bench.done().await;
    let held = bench.running.record(3).unwrap();
    assert_eq!(held.request.text(), Text::Text(SENT.to_owned()));
    assert_eq!(held.response.as_ref().unwrap().status, 418);
    assert!(
        kinds(&held).contains(&PhaseKind::Held),
        "{:?}",
        kinds(&held)
    );

    bench.running.clear_records();
    assert!(bench.running.record(1).is_none());
}
