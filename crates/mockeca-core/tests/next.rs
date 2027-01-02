//! "Next time" and "Mock this response": changing the project from a captured exchange
//! (SPEC section 7).

mod common;

use std::{
    fs,
    path::{Path, PathBuf},
};

use common::{Bench, failed};
use mockeca_core::{
    capture::{Kept, Message, Record},
    hosts::HostAction,
    next::{Answer, Unusable},
    project::{Match, Project, Respond},
    proxy::{Breakpoint, Decision, Event, Side},
};

/// A project folder that is removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("mockeca-next-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Project::default().save(&folder).unwrap();
        Self(folder)
    }

    fn load(&self) -> Project {
        Project::load(&self.0).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn bench(folder: &Path) -> Bench {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let project = Project::load(folder).unwrap();
    bench.running.set_project(project, folder.to_owned());
    bench
}

/// Sends one request and returns the answer the app got.
async fn call(bench: &mut Bench, path: &str, body: &'static str) -> (u16, String, Option<String>) {
    let response = bench.send("POST", path, body).await.unwrap().unwrap();
    let status = response.status().as_u16();
    let by = response.headers().get("x-mockeca");
    let by = by.map(|value| value.to_str().unwrap().to_owned());
    (status, response.text().await.unwrap(), by)
}

const SECRET: &str = r#"{"access_token":"abc123","total": 8.90}"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_response_becomes_the_mock_of_the_next_calls_with_its_secrets_hidden() {
    let folder = Folder::new("mock");
    let mut bench = bench(&folder.0).await;
    call(&mut bench, "/orders?page=1", SECRET).await;

    let next = bench.running.next(1, None).unwrap();
    assert_eq!((next.endpoint, next.answer), (None, Answer::Unmatched));

    let record = bench.running.record(1).unwrap();
    let mock = bench
        .running
        .change_project(|project| {
            let (_, mock) = project.mock_of(&record, "Copy of 15:12", false)?;
            project.choose(&record, &Answer::Mock(mock.clone()))?;
            Ok(mock)
        })
        .unwrap();
    assert_eq!(mock, "copy-of-15-12");

    // The same call, with another query, is now answered by the project.
    let (status, body, by) = call(&mut bench, "/orders?page=2", "{}").await;
    assert_eq!(status, 201);
    assert_eq!(body, r#"{"access_token":"(hidden)","total": 8.90}"#);
    assert_eq!(by.as_deref(), Some("Copy of 15:12"));
    assert_eq!(bench.calls(), 1);

    let saved = folder.load();
    // The project reads the host it mocks, also without the app.
    let hosts: Vec<_> = saved.settings.hosts.iter().collect();
    assert_eq!(hosts.len(), 1);
    assert_eq!(
        (hosts[0].pattern.as_str(), hosts[0].action),
        ("localhost", HostAction::Read)
    );
    let endpoint = &saved.endpoints["post-orders"];
    assert_eq!(endpoint.host.as_deref(), Some("localhost"));
    assert_eq!(endpoint.path, "/orders");
    let text = fs::read_to_string(folder.0.join("endpoints/post-orders.json")).unwrap();
    assert!(!text.contains("abc123"), "{text}");

    let next = bench.running.next(1, None).unwrap();
    assert_eq!(next.endpoint.as_deref(), Some("post-orders"));
    assert_eq!(next.answer, Answer::Mock(mock.clone()));
    assert_eq!(next.mocks, [(mock, "Copy of 15:12".to_owned(), Some(201))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn who_answers_and_the_delay_are_chosen_from_a_request() {
    let folder = Folder::new("choose");
    let mut bench = bench(&folder.0).await;
    call(&mut bench, "/pay", "{}").await;
    let record = bench.running.record(1).unwrap();
    let choose = |bench: &Bench, answer: &Answer| {
        bench
            .running
            .change_project(|project| project.choose(&record, answer))
            .unwrap();
        bench.running.next(1, None).unwrap()
    };

    // A failure is kept as a mock of the endpoint, and only once.
    let next = choose(&bench, &Answer::ServerError);
    assert_eq!(next.answer, Answer::Mock("server-error".to_owned()));
    assert_eq!(call(&mut bench, "/pay", "{}").await.0, 500);
    choose(&bench, &Answer::NoConnection);
    assert!(failed(bench.send("POST", "/pay", "{}").await.unwrap()).await);
    let next = choose(&bench, &Answer::ServerError);
    assert_eq!(next.mocks.len(), 2);

    let next = choose(&bench, &Answer::Real);
    assert_eq!(next.answer, Answer::Real);
    assert_eq!(call(&mut bench, "/pay", "{}").await.0, 201);
    assert_eq!(choose(&bench, &Answer::Unmatched).answer, Answer::Unmatched);

    bench
        .running
        .change_project(|project| project.delay(&record, 500))
        .unwrap();
    assert_eq!(choose(&bench, &Answer::Real).delay_ms, 500);
    assert_eq!(folder.load().endpoints["post-pay"].respond.delay_ms(), 500);

    // A mock for one use is no longer the answer after it.
    choose(&bench, &Answer::ServerError);
    bench
        .running
        .change_project(|project| project.set_once("post-pay", "server-error", true))
        .unwrap();
    assert!(bench.running.next(1, None).unwrap().once);
    assert_eq!(call(&mut bench, "/pay", "{}").await.0, 500);
    let next = bench.running.next(1, None).unwrap();
    assert_eq!((next.answer, next.once), (Answer::Unmatched, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_breakpoint_of_the_app_stops_with_the_answer_ready() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let breakpoint = Breakpoint {
        method: "POST".to_owned(),
        host: "localhost".to_owned(),
        path: "/pay".to_owned(),
        side: Side::Response,
    };
    bench.running.set_breakpoint(breakpoint.clone(), true);

    let request = bench.send("POST", "/pay", "{}");
    loop {
        if let Event::Held { side, .. } = bench.next().await {
            assert_eq!(side, Side::Response);
            break;
        }
    }
    assert_eq!(bench.calls(), 1);
    assert!(bench.running.decide(1, Decision::Continue));
    assert_eq!(request.await.unwrap().unwrap().status(), 201);

    // With no project there is nothing to choose.
    assert!(bench.running.next(1, None).is_none());
    let changed = bench.running.change_project(|_| Ok(()));
    assert_eq!(changed.unwrap_err().to_string(), "no project is open");

    bench.running.set_breakpoint(breakpoint, false);
    assert_eq!(call(&mut bench, "/pay", "{}").await.0, 201);
}

fn record(url: &str, body: &'static str) -> Record {
    let method = "POST".parse().unwrap();
    let mut record = Record::new(
        method,
        url.to_owned(),
        Default::default(),
        std::time::Instant::now(),
    );
    record.request.body = Kept::whole(body.as_bytes().into());
    record
}

#[test]
fn a_project_is_made_only_in_an_empty_folder() {
    let folder = Folder::new("create");
    let empty = folder.0.join("Empty.mockeca");
    let other = folder.0.join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("notes.txt"), "mine").unwrap();

    Project::create(&empty).unwrap();
    // A folder that is a project already stays as it is.
    Project::create(&folder.0).unwrap();

    assert_eq!(Project::load(&empty).unwrap(), Project::default());
    let refused = Project::create(&other).unwrap_err();
    assert!(refused.reason.contains("empty folder"), "{refused}");
    assert_eq!(fs::read_dir(&other).unwrap().count(), 1);
}

#[test]
fn a_graphql_operation_is_an_endpoint_of_its_own() {
    let mut project = Project::default();
    let url = "https://api.example.com/graphql";
    let stores = record(url, r#"{"operationName":"SearchStores"}"#);
    let orders = record(url, r#"{"operationName":"Orders"}"#);

    let first = project.endpoint_for(&stores).unwrap();
    let second = project.endpoint_for(&orders).unwrap();

    assert_eq!(first, "post-graphql-searchstores");
    assert_eq!(second, "post-graphql-orders");
    assert_eq!(project.endpoint_for(&stores).unwrap(), first);
    assert_eq!(
        project.endpoints[&first].matching,
        Match::Graphql {
            operation: "SearchStores".to_owned()
        }
    );
    assert_eq!(project.endpoints[&first].respond, Respond::default());
}

#[test]
fn a_mock_is_not_made_of_what_is_not_there_or_not_text() {
    let mut project = Project::default();
    let mut exchange = record("https://api.example.com/logo", "");
    assert_eq!(
        project.mock_of(&exchange, "Logo", false),
        Err(Unusable::NoResponse)
    );

    let message = Message {
        body: Kept::whole(vec![0xff, 0xfe].into()),
        ..Message::default()
    };
    exchange.response = Some(mockeca_core::capture::Answer {
        status: 200,
        message,
    });
    assert_eq!(
        project.mock_of(&exchange, "Logo", false),
        Err(Unusable::NotText)
    );
    assert!(project.endpoints.is_empty());
}
