//! What happens to a request of a host that is read, in the order of SPEC section 3.

mod common;

use std::{collections::BTreeMap, io::Read, path::PathBuf, time::Instant};

use common::{Bench, failed};
use flate2::{Compression, read::GzEncoder};
use mockeca_core::{
    hosts::HostAction,
    project::{
        Action, Choice, Condition, Endpoint, Failure, Field, Join, Match, Mock, MockBody, Op,
        Project, Respond, Rule, RuleSet, Scenario, Settings, Stops, Unmatched, VERSION,
    },
    proxy::{By, Decision, DeviceId, DeviceSettings, Event, Origin, Side, Step},
    session::Source,
};

const NO_MOCK: &str = r#"{"error":"no_mock","message":"No mock for this endpoint."}"#;
/// A body that a parser would not give back as it is.
const TEXT: &str = "{ \"price\" : 8.90, \"id\": 9007199254740993 }\n";

fn mock(name: &str, body: &str) -> Mock {
    Mock {
        id: "one".to_owned(),
        name: name.to_owned(),
        status: Some(203),
        delay_ms: 0,
        headers: vec![("X-Kind".to_owned(), "test".to_owned())],
        body: Some(MockBody::Text {
            text: body.to_owned(),
        }),
        failure: None,
    }
}

fn endpoint(path: &str, respond: Respond) -> Endpoint {
    Endpoint {
        version: VERSION,
        method: "GET".to_owned(),
        host: None,
        path: path.to_owned(),
        matching: Match::Path,
        respond,
        breakpoint: Stops::default(),
        mocks: vec![mock("On the way", TEXT)],
    }
}

fn fixed(once: bool) -> Respond {
    Respond::Fixed {
        answer: "one".to_owned(),
        once,
        delay_ms: 0,
    }
}

/// A bench whose proxy has these endpoints, and the unmatched policy "return an error".
async fn bench(endpoints: Vec<(&str, Endpoint)>) -> Bench {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let endpoints = endpoints
        .into_iter()
        .map(|(id, endpoint)| (id.to_owned(), endpoint));
    let project = Project {
        settings: Settings {
            unmatched: Unmatched::Error { status: 501 },
            ..Settings::default()
        },
        endpoints: endpoints.collect::<BTreeMap<_, _>>(),
        ..Project::default()
    };
    bench.running.set_project(project, PathBuf::new());
    bench
}

async fn get(bench: &Bench, path: &str) -> reqwest::Response {
    bench.send("GET", path, "").await.unwrap().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_answers_byte_for_byte_and_the_server_is_not_called() {
    let mut bench = bench(vec![("order", endpoint("/v1/orders/:id", fixed(false)))]).await;

    let response = get(&bench, "/v1/orders/7").await;

    assert_eq!(response.status(), 203);
    assert_eq!(response.headers()["x-mockeca"], "On the way");
    assert_eq!(response.headers()["x-kind"], "test");
    assert_eq!(
        response.headers()["content-type"],
        "application/json; charset=utf-8"
    );
    assert_eq!(response.bytes().await.unwrap(), TEXT.as_bytes());
    assert_eq!(bench.calls(), 0);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Answered {
            id: 1,
            status: 203,
            by: By::Mock("On the way".to_owned())
        }
    );
    assert_eq!(
        bench.steps().await,
        [
            Step::Host,
            Step::Endpoint(Some("order".to_owned())),
            Step::RequestBreakpoint(false),
            Step::Choice(Some(Source::Endpoint)),
            Step::Mocked("On the way".to_owned()),
            Step::Rule(None),
            Step::ResponseBreakpoint(false),
            Step::Delivered { delay_ms: 0 },
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_mock_and_real_server_are_not_the_same() {
    let none = endpoint("/none", Respond::default());
    let real = endpoint("/real", Respond::Real { delay_ms: 0 });
    let mut bench = bench(vec![("none", none), ("real", real)]).await;

    let unmatched = get(&bench, "/nowhere").await;
    let without = get(&bench, "/none").await;
    let server = get(&bench, "/real").await;

    for response in [unmatched, without] {
        assert_eq!(response.status(), 501);
        assert_eq!(response.headers()["x-mockeca"], "no mock");
        assert_eq!(response.text().await.unwrap(), NO_MOCK);
    }
    assert_eq!(server.status(), 201);
    // A real answer never says that it is simulated.
    assert!(!server.headers().contains_key("x-mockeca"));
    assert_eq!(bench.calls(), 1);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert!(matches!(
        bench.next().await,
        Event::Answered { by: By::NoMock, .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_for_one_use_answers_once() {
    let bench = bench(vec![("order", endpoint("/once", fixed(true)))]).await;

    assert_eq!(get(&bench, "/once").await.status(), 203);
    assert_eq!(get(&bench, "/once").await.status(), 501);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_is_not_plain_text_is_encoded_in_the_header() {
    let mut accented = endpoint("/name", fixed(false));
    accented.mocks = vec![mock("Café crème, 100%", "{}")];
    let bench = bench(vec![("name", accented)]).await;

    let response = get(&bench, "/name").await;

    assert_eq!(
        response.headers()["x-mockeca"],
        "Caf%C3%A9 cr%C3%A8me, 100%25"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_breakpoint_of_the_project_stops_before_the_mock() {
    let mut stopped = endpoint("/stop", fixed(false));
    stopped.breakpoint = Stops {
        request: true,
        response: true,
    };
    let mut bench = bench(vec![("stop", stopped)]).await;
    let held = |id, side| Event::Held {
        id,
        side,
        origin: Origin::Project,
    };

    // Going on: the mock answers, and stops again with the answer ready.
    let request = bench.send("GET", "/stop", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(bench.next().await, held(1, Side::Request));
    assert!(bench.running.decide(1, Decision::Continue));
    assert_eq!(bench.next().await, held(1, Side::Response));
    assert!(bench.running.decide(1, Decision::Continue));
    assert_eq!(request.await.unwrap().unwrap().status(), 203);
    assert!(matches!(bench.next().await, Event::Answered { .. }));

    // An answer given at the request is final: no response breakpoint after it.
    let request = bench.send("GET", "/stop", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(bench.next().await, held(2, Side::Request));
    let typed = Decision::Answer {
        status: 418,
        body: "[]".to_owned(),
    };
    assert!(bench.running.decide(2, typed));
    let response = request.await.unwrap().unwrap();
    assert_eq!(response.status(), 418);
    assert_eq!(response.headers()["x-mockeca"], "breakpoint");
    assert_eq!(
        bench.next().await,
        Event::Answered {
            id: 2,
            status: 418,
            by: By::Popup
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_response_breakpoint_holds_what_the_server_said_and_can_replace_it() {
    let mut real = endpoint("/real", Respond::Real { delay_ms: 0 });
    real.breakpoint.response = true;
    let mut bench = bench(vec![("real", real)]).await;

    let request = bench.send("GET", "/real", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert!(matches!(
        bench.next().await,
        Event::Held {
            side: Side::Response,
            ..
        }
    ));
    assert_eq!(bench.calls(), 1);
    let typed = Decision::Answer {
        status: 500,
        body: "{}".to_owned(),
    };
    assert!(bench.running.decide(1, typed));

    assert_eq!(request.await.unwrap().unwrap().status(), 500);
    assert!(matches!(
        bench.next().await,
        Event::Answered { by: By::Popup, .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_typed_at_a_popup_has_its_dynamic_values_filled_in() {
    let post = |path: &str, respond| {
        let mut endpoint = endpoint(path, respond);
        endpoint.method = "POST".to_owned();
        endpoint
    };
    let mut at_request = post("/ask/:id", fixed(false));
    at_request.breakpoint.request = true;
    let mut at_response = post("/real", Respond::Real { delay_ms: 0 });
    at_response.breakpoint.response = true;
    let ruled = post("/ruled", Respond::Real { delay_ms: 0 });
    let project = Project {
        endpoints: BTreeMap::from([
            ("ask".to_owned(), at_request),
            ("real".to_owned(), at_response),
            ("ruled".to_owned(), ruled),
        ]),
        rules: vec![Rule {
            path: "/ruled".to_owned(),
            ..rule(
                "stop",
                vec![condition(Field::Status, Op::Is, "201")],
                vec![Action::Breakpoint],
            )
        }],
        ..Project::default()
    };
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.running.set_project(project, PathBuf::new());

    let typed = r#"{"order":"{{body.order}}","call":"{{count}}","note":"order {{body.order}}"}"#;
    let filled = r#"{"order":7.50,"call":1,"note":"order 7.50"}"#;
    for (id, path) in [(1, "/ask/9"), (2, "/real"), (3, "/ruled")] {
        let request = bench.send("POST", path, r#"{"order": 7.50}"#);
        assert!(matches!(bench.next().await, Event::Request { .. }));
        let event = bench.next().await;
        assert!(matches!(event, Event::Held { .. }), "{path}: {event:?}");
        let answer = Decision::Answer {
            status: 200,
            body: typed.to_owned(),
        };
        assert!(bench.running.decide(id, answer));

        let response = request.await.unwrap().unwrap();
        assert_eq!(response.text().await.unwrap(), filled, "{path}");
        assert!(matches!(bench.next().await, Event::Answered { .. }));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn while_paused_traffic_goes_to_the_server_unseen() {
    let mut stopped = endpoint("/paused", fixed(false));
    stopped.breakpoint.request = true;
    let mut bench = bench(vec![("paused", stopped)]).await;
    bench.running.set_paused(true);

    let client = bench.client(bench.origin_ca.clone());
    // Not decrypted either: the certificate shown is the server's.
    let response = client
        .get(bench.https("localhost", "/paused"))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 201);
    bench.running.set_paused(false);
    let mocked = bench.send("GET", "/paused", "");
    // The first event is the one of the second request.
    assert!(matches!(bench.next().await, Event::Request { id: 1, .. }));
    mocked.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_delay_of_an_endpoint_also_applies_to_the_server() {
    let slow = endpoint("/slow", Respond::Real { delay_ms: 300 });
    let mut bench = bench(vec![("slow", slow)]).await;
    let started = Instant::now();

    let response = get(&bench, "/slow").await;

    assert_eq!(response.status(), 201);
    assert!(started.elapsed().as_millis() >= 300);
    assert_eq!(
        bench.steps().await.last(),
        Some(&Step::Delivered { delay_ms: 300 })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_read_to_choose_the_endpoint_still_reaches_the_server_as_it_was() {
    let mut card = endpoint("/pay", fixed(false));
    card.method = "POST".to_owned();
    card.matching = Match::Body {
        field: "method".to_owned(),
        value: "card".to_owned(),
    };
    let mut other = endpoint("/pay", Respond::Real { delay_ms: 0 });
    other.method = "POST".to_owned();
    let bench = bench(vec![("card", card), ("other", other)]).await;
    let pix = "{ \"method\": \"pix\", \"amount\": 8.90 }";

    let mocked = bench
        .send("POST", "/pay", r#"{"method":"card"}"#)
        .await
        .unwrap()
        .unwrap();
    let forwarded = bench.send("POST", "/pay", pix).await.unwrap().unwrap();

    assert_eq!(mocked.status(), 203);
    // The test server answers with what it received.
    assert_eq!(forwarded.status(), 201);
    assert_eq!(forwarded.bytes().await.unwrap(), pix.as_bytes());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_hosts_of_a_project_are_read_while_it_is_open() {
    let mut bench = Bench::start("example.com", HostAction::Read).await;
    let project = Project {
        settings: Settings {
            hosts: vec![mockeca_core::project::Host {
                pattern: "localhost".to_owned(),
                action: HostAction::Read,
            }],
            ..Settings::default()
        },
        ..Project::default()
    };
    bench.running.set_project(project, PathBuf::new());

    assert_eq!(get(&bench, "/users").await.status(), 201);
    assert!(matches!(bench.next().await, Event::Request { .. }));

    bench.running.close_project();
    let client = bench.client(bench.origin_ca.clone());
    let response = client
        .get(bench.https("localhost", "/users"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
}

/// A bench with one endpoint without a mock, and this unmatched policy.
async fn unmatched(policy: Unmatched) -> Bench {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let project = Project {
        settings: Settings {
            unmatched: policy,
            ..Settings::default()
        },
        ..Project::default()
    };
    bench.running.set_project(project, PathBuf::new());
    bench
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_connection_is_a_network_error_and_not_an_answer() {
    let mut bench = unmatched(Unmatched::Drop).await;

    // Over HTTP/2, in a tunnel, and over HTTP/1.1.
    let secure = bench.send("GET", "/drop", "").await.unwrap();
    let plain = bench
        .client(bench.origin_ca.clone())
        .get("http://localhost:1/drop")
        .send()
        .await;

    assert!(failed(secure).await);
    assert!(failed(plain).await);
    assert_eq!(bench.calls(), 0);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Dropped {
            id: 1,
            by: By::NoMock
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_unmatched_policy_can_stop_and_ask() {
    let mut bench = unmatched(Unmatched::Breakpoint).await;

    let request = bench.send("GET", "/ask", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Held {
            id: 1,
            side: Side::Request,
            origin: Origin::Unmatched
        }
    );
    assert!(bench.running.decide(1, Decision::Continue));
    assert_eq!(request.await.unwrap().unwrap().status(), 201);

    // With the breakpoints off, it goes on.
    bench.running.set_breakpoints_active(false);
    assert_eq!(get(&bench, "/ask").await.status(), 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_the_mocks_off_the_server_answers_and_breakpoints_still_stop() {
    let mut mocked = endpoint("/mocked", fixed(false));
    mocked.breakpoint.request = true;
    let mut bench = bench(vec![("mocked", mocked)]).await;
    bench.running.set_mocks_active(false);

    // The policy would return an error: it is skipped.
    assert_eq!(get(&bench, "/nowhere").await.status(), 201);
    let request = bench.send("GET", "/mocked", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert!(matches!(bench.next().await, Event::Response { .. }));
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert!(matches!(bench.next().await, Event::Held { .. }));
    assert!(bench.running.decide(2, Decision::Continue));

    assert_eq!(request.await.unwrap().unwrap().status(), 201);
    assert_eq!(bench.calls(), 2);

    bench.running.set_mocks_active(true);
    bench.running.set_breakpoints_active(false);
    assert_eq!(get(&bench, "/mocked").await.status(), 203);
}

/// A project with one endpoint at `/kind` that answers with this mock, in `folder`.
fn with_mock(mock: Mock, delay_ms: u64, bench: &Bench, folder: PathBuf) {
    let mut kind = endpoint("/kind", fixed(false));
    kind.respond = Respond::Fixed {
        answer: mock.id.clone(),
        once: false,
        delay_ms,
    };
    kind.mocks = vec![mock];
    let project = Project {
        endpoints: BTreeMap::from([("kind".to_owned(), kind)]),
        ..Project::default()
    };
    bench.running.set_project(project, folder);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_mock_sends_the_file_with_the_type_of_its_name() {
    let folder = std::env::temp_dir().join(format!("mockeca-file-mock-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("files")).unwrap();
    let bytes = [0x25, 0x50, 0x44, 0x46, 0x00, 0xff];
    std::fs::write(folder.join("files/receipt.pdf"), bytes).unwrap();
    let bench = Bench::start("localhost", HostAction::Read).await;
    let mut file = mock("Receipt", "");
    file.headers = Vec::new();
    file.body = Some(MockBody::File {
        file: "files/receipt.pdf".to_owned(),
    });
    with_mock(file.clone(), 0, &bench, folder.clone());

    let response = get(&bench, "/kind").await;

    assert_eq!(response.headers()["content-type"], "application/pdf");
    assert_eq!(response.headers()["x-mockeca"], "Receipt");
    assert_eq!(response.bytes().await.unwrap().as_ref(), bytes);

    // The file gone: the app is told, and it does not pass for an answer.
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(get(&bench, "/kind").await.status(), 502);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_with_no_connection_drops_it_after_the_delays() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let mut offline = mock("Offline", "");
    offline.failure = Some(Failure::NoConnection);
    offline.delay_ms = 200;
    with_mock(offline, 100, &bench, PathBuf::new());
    let started = Instant::now();

    let answer = bench.send("GET", "/kind", "").await.unwrap();

    assert!(failed(answer).await);
    assert!(started.elapsed().as_millis() >= 300);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Dropped {
            id: 1,
            by: By::Mock("Offline".to_owned())
        }
    );
    assert_eq!(bench.calls(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_that_times_out_never_answers() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let mut silent = mock("Silent", "");
    silent.failure = Some(Failure::Timeout);
    with_mock(silent, 0, &bench, PathBuf::new());

    let request = bench.send("GET", "/kind", "");

    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert!(matches!(bench.next().await, Event::Stalled { .. }));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!request.is_finished());
    request.abort();
    assert_eq!(bench.next().await, Event::GaveUp { id: 1 });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_is_filled_in_from_the_request_on_every_call() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let mut order = mock("Order", "");
    order.headers = vec![("X-Order".to_owned(), "{{path.id}}".to_owned())];
    order.body = Some(MockBody::Text {
        text: r#"{"id": "{{path.id}}", "call": "{{count}}", "sent": "{{body.amount}}"}"#.to_owned(),
    });
    let mut orders = endpoint("/orders/:id", fixed(false));
    orders.method = "POST".to_owned();
    orders.mocks = vec![order];
    let project = Project {
        endpoints: BTreeMap::from([("orders".to_owned(), orders)]),
        ..Project::default()
    };
    bench.running.set_project(project, PathBuf::new());

    for (id, call) in [("7", 1), ("9", 2)] {
        let response = bench
            .send("POST", &format!("/orders/{id}"), r#"{"amount": 8.90}"#)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(response.headers()["x-order"], id);
        let expected = format!(r#"{{"id": "{id}", "call": {call}, "sent": 8.90}}"#);
        assert_eq!(response.text().await.unwrap(), expected);
    }
}

/// Bytes that no parser and no decoder would give back: they must not be touched.
const AS_SENT: &str = "\u{1f}\u{8b} 8.90 9007199254740993 {\"a\" :1 }\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_compressed_answer_of_the_server_arrives_as_it_was_sent() {
    let mut real = endpoint("/real", Respond::Real { delay_ms: 0 });
    real.method = "POST".to_owned();
    real.breakpoint.response = true;
    let mut bench = bench(vec![("real", real)]).await;

    for encoding in ["gzip", "br", "zstd"] {
        let client = bench.client(bench.proxy_ca.clone());
        let request = client
            .post(bench.https("localhost", "/real"))
            .header("x-encoding", encoding)
            .body(AS_SENT);
        let request = tokio::spawn(request.send());
        assert!(matches!(bench.next().await, Event::Request { .. }));
        let Event::Held { id, .. } = bench.next().await else {
            panic!("not held");
        };
        // Looked at and let go: nothing changes.
        assert!(bench.running.decide(id, Decision::Continue));
        let response = request.await.unwrap().unwrap();

        assert_eq!(response.headers()["content-encoding"], encoding);
        assert_eq!(response.bytes().await.unwrap(), AS_SENT.as_bytes());
        assert!(matches!(bench.next().await, Event::Response { .. }));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_compressed_request_is_read_to_match_and_reaches_the_server_as_it_was_sent() {
    // `{"method":"card","amount":8.90}`, compressed with br.
    const CARD: &[u8] = b"\x21\x78\x00\x04{\"method\":\"card\",\"amount\":8.90}\x03";
    let mut card = endpoint("/pay", fixed(false));
    card.method = "POST".to_owned();
    card.matching = Match::Body {
        field: "method".to_owned(),
        value: "card".to_owned(),
    };
    card.mocks = vec![mock("Card", r#"{"sent": "{{body.amount}}"}"#)];
    let mut pix = card.clone();
    pix.matching = Match::Body {
        field: "method".to_owned(),
        value: "pix".to_owned(),
    };
    let bench = bench(vec![("card", card), ("pix", pix)]).await;
    let send = |encoding: &'static str| {
        bench
            .client(bench.proxy_ca.clone())
            .post(bench.https("localhost", "/pay"))
            .header("content-encoding", encoding)
            .body(CARD)
            .send()
    };

    let mocked = send("br").await.unwrap();
    // Said to be in an encoding that cannot be read, it matches nothing: the policy answers.
    let unread = send("compress").await.unwrap();

    assert_eq!(mocked.text().await.unwrap(), r#"{"sent": 8.90}"#);
    assert_eq!(unread.status(), 501);

    bench.running.set_mocks_active(false);
    let forwarded = send("br").await.unwrap();
    assert_eq!(forwarded.bytes().await.unwrap(), CARD);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_never_ends_arrives_in_pieces() {
    let real = endpoint("/endless", Respond::Real { delay_ms: 0 });
    let bench = bench(vec![("endless", real)]).await;

    let mut response = get(&bench, "/endless").await;
    let first = tokio::time::timeout(common::SOON, response.chunk()).await;

    assert_eq!(first.unwrap().unwrap().unwrap(), "data: 1\n\n");
}

/// A rule for every request, named after its first action.
fn rule(id: &str, conditions: Vec<Condition>, actions: Vec<Action>) -> Rule {
    Rule {
        id: id.to_owned(),
        name: id.to_owned(),
        enabled: true,
        method: None,
        path: "*".to_owned(),
        conditions,
        actions,
    }
}

fn condition(field: Field, op: Op, value: &str) -> Condition {
    Condition {
        join: Join::And,
        field,
        name: None,
        op,
        value: value.to_owned(),
    }
}

/// A bench whose project has only these rules.
async fn ruled(rules: Vec<Rule>) -> Bench {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let project = Project {
        rules,
        ..Project::default()
    };
    bench.running.set_project(project, PathBuf::new());
    bench
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_changes_one_field_of_a_compressed_answer() {
    let change = Action::ChangeField {
        path: "price".to_owned(),
        value: "null".to_owned(),
    };
    let on_status = condition(Field::ResponseBody, Op::Contains, "8.90");
    let mut bench = ruled(vec![rule("No price", vec![on_status], vec![change])]).await;
    let mut compressed = Vec::new();
    GzEncoder::new(TEXT.as_bytes(), Compression::default())
        .read_to_end(&mut compressed)
        .unwrap();

    let response = bench
        .client(bench.proxy_ca.clone())
        .post(bench.https("localhost", "/product"))
        .header("x-encoding", "gzip")
        .body(compressed)
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 201);
    assert_eq!(response.headers()["x-mockeca"], "No price");
    assert!(!response.headers().contains_key("content-encoding"));
    assert_eq!(response.text().await.unwrap(), TEXT.replace("8.90", "null"));
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Answered {
            id: 1,
            status: 201,
            by: By::Rule("No price".to_owned())
        }
    );
    let steps = bench.steps().await;
    assert_eq!(
        steps[steps.len() - 6..],
        [
            Step::Forwarded,
            Step::Received { status: 201 },
            Step::Rule(Some("No price".to_owned())),
            Step::Changed {
                status: None,
                body: true,
                wait_ms: 0,
                dropped: false,
            },
            Step::ResponseBreakpoint(false),
            Step::Delivered { delay_ms: 0 },
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_first_enabled_rule_that_matches_runs() {
    let status = |status| vec![Action::SetStatus { status }];
    let mut off = rule("off", Vec::new(), status(500));
    off.enabled = false;
    let third = condition(Field::Call, Op::Is, "3");
    let bench = ruled(vec![
        off,
        rule("third", vec![third], status(401)),
        rule("rest", Vec::new(), status(503)),
        rule("never", Vec::new(), status(504)),
    ])
    .await;

    let mut seen = Vec::new();
    for _ in 0..4 {
        seen.push(get(&bench, "/token").await.status().as_u16());
    }

    assert_eq!(seen, [503, 503, 401, 503]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_that_only_reads_the_request_stops_it_before_the_server() {
    let path = condition(Field::RequestBody, Op::Contains, "card");
    let stop = rule("Card", vec![path], vec![Action::Breakpoint]);
    let mut bench = ruled(vec![stop]).await;

    let request = bench.send("POST", "/pay", "card");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Held {
            id: 1,
            side: Side::Request,
            origin: Origin::Rule
        }
    );
    assert_eq!(bench.calls(), 0);
    assert!(bench.running.decide(1, Decision::Continue));
    // Not held again with the answer.
    assert_eq!(request.await.unwrap().unwrap().status(), 201);
    assert!(matches!(bench.next().await, Event::Response { .. }));

    bench.running.set_breakpoints_active(false);
    let passed = bench.send("POST", "/pay", "card");
    assert_eq!(passed.await.unwrap().unwrap().status(), 201);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_that_reads_the_answer_stops_it_after_the_server() {
    let ok = condition(Field::Status, Op::Is, "201");
    let actions = vec![Action::SetStatus { status: 500 }, Action::Breakpoint];
    let mut bench = ruled(vec![rule("Broken", vec![ok], actions)]).await;
    // With the mocks off the rule changes nothing, and still stops.
    bench.running.set_mocks_active(false);

    let request = bench.send("GET", "/orders", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Held {
            id: 1,
            side: Side::Response,
            origin: Origin::Rule
        }
    );
    assert_eq!(bench.calls(), 1);
    assert!(bench.running.decide(1, Decision::Continue));

    let response = request.await.unwrap().unwrap();
    assert_eq!(response.status(), 201);
    assert!(!response.headers().contains_key("x-mockeca"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_can_wait_and_drop_and_does_not_touch_what_the_popup_answered() {
    let actions = vec![Action::Wait { seconds: 1 }, Action::Drop];
    let mut bench = ruled(vec![rule("Down", Vec::new(), actions)]).await;
    let started = Instant::now();

    assert!(failed(bench.send("GET", "/down", "").await.unwrap()).await);
    assert!(started.elapsed().as_millis() >= 1000);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Dropped {
            id: 1,
            by: By::Rule("Down".to_owned())
        }
    );

    bench.stop_at("GET", "/down");
    let request = bench.send("GET", "/down", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert!(matches!(bench.next().await, Event::Held { .. }));
    let typed = Decision::Answer {
        status: 200,
        body: "{}".to_owned(),
    };
    assert!(bench.running.decide(2, typed));
    let response = request.await.unwrap().unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), "{}");
}

/// Two endpoints with a mock each, and two scenarios that choose otherwise.
async fn switched() -> Bench {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let mut orders = endpoint("/orders", fixed(false));
    orders.mocks.push(Mock {
        id: "late".to_owned(),
        name: "Late".to_owned(),
        ..mock("", "[]")
    });
    let products = endpoint("/products", fixed(false));
    let scenario = |name: &str, choices: &[(&str, Choice)], unmatched, rules| Scenario {
        name: name.to_owned(),
        choices: choices
            .iter()
            .map(|(id, choice)| ((*id).to_owned(), choice.clone()))
            .collect(),
        unmatched,
        rules,
    };
    let project = Project {
        endpoints: BTreeMap::from([
            ("orders".to_owned(), orders),
            ("products".to_owned(), products),
        ]),
        rules: vec![rule(
            "Gone",
            Vec::new(),
            vec![Action::SetStatus { status: 410 }],
        )],
        scenarios: vec![
            scenario(
                "Everything down",
                &[
                    ("orders", Choice::ServerError),
                    ("products", Choice::NoConnection),
                ],
                Unmatched::Error { status: 501 },
                RuleSet::None,
            ),
            scenario(
                "Late",
                &[
                    ("orders", Choice::Mock("late".to_owned())),
                    ("products", Choice::Breakpoint),
                ],
                Unmatched::Pass,
                RuleSet::Only("Gone".to_owned()),
            ),
        ],
        ..Project::default()
    };
    bench.running.set_project(project, PathBuf::new());
    bench
}

#[tokio::test(flavor = "multi_thread")]
async fn the_active_scenario_chooses_for_every_endpoint() {
    let mut bench = switched().await;
    assert!(!bench.running.set_scenario(Some("Missing")));
    assert!(bench.running.set_scenario(Some("Everything down")));

    let orders = get(&bench, "/orders").await;
    let products = bench.send("GET", "/products", "").await.unwrap();
    let other = get(&bench, "/other").await;

    assert_eq!(orders.status(), 500);
    assert_eq!(orders.headers()["x-mockeca"], "Everything down");
    assert_eq!(
        orders.text().await.unwrap(),
        r#"{"error":"server_error","message":"Simulated server error."}"#
    );
    assert!(failed(products).await);
    // Its own policy for what has no endpoint, and none of the rules.
    assert_eq!(other.status(), 501);
    assert_eq!(bench.calls(), 0);
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Answered {
            id: 1,
            status: 500,
            by: By::Scenario("Everything down".to_owned())
        }
    );

    // Off again: the endpoint's own choice, and the project's rules.
    assert!(bench.running.set_scenario(None));
    assert_eq!(get(&bench, "/orders").await.status(), 410);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_scenario_of_a_device_wins_over_the_active_one() {
    let mut bench = switched().await;
    let device = DeviceId::Local(bench.running.address().port());
    let own = DeviceSettings {
        scenario: Some("Late".to_owned()),
        ..DeviceSettings::default()
    };
    bench.running.set_scenario(Some("Everything down"));
    assert!(bench.running.set_device(device, own));

    // Its mock, and the one rule the scenario keeps.
    let orders = get(&bench, "/orders").await;
    assert_eq!(orders.status(), 410);
    assert_eq!(orders.headers()["x-mockeca"], "Gone");
    assert_eq!(orders.text().await.unwrap(), "[]");
    assert!(
        bench
            .steps()
            .await
            .contains(&Step::Choice(Some(Source::DeviceScenario(
                "Late".to_owned()
            ))))
    );

    // Its choice to stop.
    let request = bench.send("GET", "/products", "");
    assert!(matches!(bench.next().await, Event::Request { .. }));
    assert_eq!(
        bench.next().await,
        Event::Held {
            id: 2,
            side: Side::Request,
            origin: Origin::Scenario
        }
    );
    assert!(bench.running.decide(2, Decision::Continue));
    assert_eq!(request.await.unwrap().unwrap().status(), 410);

    bench.running.set_device(device, DeviceSettings::default());
    assert_eq!(get(&bench, "/orders").await.status(), 500);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_policy_changes_while_running_and_stays_in_the_project() {
    let folder = std::env::temp_dir().join(format!("mockeca-policy-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("project.json"),
        r#"{"version": 1, "mask": ["x-session"]}"#,
    )
    .unwrap();
    let bench = Bench::start("localhost", HostAction::Read).await;
    let project = Project::load(&folder).unwrap();
    bench.running.set_project(project, folder.clone());
    assert_eq!(get(&bench, "/nowhere").await.status(), 201);

    let teapot = Unmatched::Error { status: 418 };
    bench.running.set_unmatched(teapot.clone()).unwrap();

    assert_eq!(get(&bench, "/nowhere").await.status(), 418);
    assert_eq!(bench.running.summary().unmatched, teapot);
    let saved = Project::load(&folder).unwrap().settings;
    assert_eq!(
        (saved.unmatched, saved.mask),
        (teapot.clone(), vec!["x-session".to_owned()])
    );

    // A file that cannot be read stays as it is, and so does the policy.
    std::fs::write(folder.join("project.json"), "{ half written").unwrap();
    assert!(bench.running.set_unmatched(Unmatched::Drop).is_err());
    assert_eq!(get(&bench, "/nowhere").await.status(), 418);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_an_answer_says_how_long_it_took_and_how_big_it_was() {
    let slow = Mock {
        delay_ms: 200,
        ..mock("Slow", TEXT)
    };
    let mut kind = endpoint("/kind", fixed(false));
    kind.mocks = vec![slow];
    let mut bench = bench(vec![("kind", kind)]).await;

    let body = get(&bench, "/kind").await.bytes().await.unwrap();

    let Event::Done {
        id,
        duration,
        size,
        content_type,
    } = bench.done().await
    else {
        panic!("not the end of an answer");
    };
    assert_eq!((id, size), (1, body.len() as u64));
    assert!(duration.as_millis() >= 200, "{duration:?}");
    assert_eq!(
        content_type.as_deref(),
        Some("application/json; charset=utf-8")
    );

    // From the server, with what it sends.
    let mut real = bench.send("GET", "/nothing", "").await.unwrap().unwrap();
    assert_eq!(real.status(), 501);
    while real.chunk().await.unwrap().is_some() {}
    assert!(matches!(bench.done().await, Event::Done { id: 2, .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_says_at_which_port_it_arrived() {
    let mut bench = bench(Vec::new()).await;
    let main = bench.running.address().port();
    let other = bench.running.listen().await.unwrap();
    assert_ne!(main, other);

    get(&bench, "/first").await;
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{other}")).unwrap();
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .tls_certs_only([reqwest::Certificate::from_der(&bench.proxy_ca).unwrap()])
        .build()
        .unwrap();
    let url = bench.https("localhost", "/second");
    // The same project answers on both.
    assert_eq!(client.get(url).send().await.unwrap().status(), 501);

    let mut arrived = Vec::new();
    while arrived.len() < 2 {
        if let Event::Request { via, .. } = bench.next().await {
            arrived.push(via);
        }
    }
    assert_eq!(arrived, [main, other]);
}
