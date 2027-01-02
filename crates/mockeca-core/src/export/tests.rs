use std::{fs, path::PathBuf};

use super::*;
use crate::{
    import::{self, Source},
    project::{
        Action, Choice, Condition, Field, Host, Join, Match, Mock, MockBody, Op, Respond, Rule,
        RuleSet, Scenario, Stops, Unmatched, VERSION,
    },
    recordings::SavedRequest,
};

/// A folder of its own for a test, gone when the test is.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("mockeca-export-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn pair(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

fn mock(id: &str, status: u16, body: MockBody) -> Mock {
    Mock {
        id: id.to_owned(),
        name: id.to_owned(),
        status: Some(status),
        delay_ms: 0,
        headers: vec![
            pair("Content-Type", "application/json"),
            pair("Set-Cookie", "secret-cookie"),
        ],
        body: Some(body),
        failure: None,
    }
}

fn endpoint(method: &str, host: &str, path: &str, mocks: Vec<Mock>) -> Endpoint {
    Endpoint {
        version: VERSION,
        method: method.to_owned(),
        host: Some(host.to_owned()),
        path: path.to_owned(),
        matching: Match::Path,
        respond: Respond::default(),
        breakpoint: Stops::default(),
        mocks,
    }
}

/// A project on disk with secrets in every place that may hold one.
fn sample(scratch: &Scratch) -> (Project, PathBuf) {
    let folder = scratch.0.join("Corner.mockeca");
    let mut project = Project::default();
    project.settings.hosts = vec![Host {
        pattern: "api.example.com".to_owned(),
        action: crate::hosts::HostAction::Read,
    }];
    let text = |text: &str| MockBody::Text {
        text: text.to_owned(),
    };
    let mut orders = endpoint(
        "GET",
        "api.example.com",
        "/v1/orders/:id",
        vec![
            mock(
                "ready",
                200,
                text("{ \"z\": 1, \"password\": \"secret-password\" }"),
            ),
            mock(
                "receipt",
                201,
                MockBody::File {
                    file: "files/receipt.json".to_owned(),
                },
            ),
        ],
    );
    orders.respond = Respond::Fixed {
        answer: "ready".to_owned(),
        once: false,
        delay_ms: 20,
    };
    orders.matching = Match::Query {
        params: [pair("access_token", "secret-query")].into(),
    };
    project.endpoints.insert("get-order".to_owned(), orders);
    project.endpoints.insert(
        "get-files".to_owned(),
        endpoint("GET", "cdn.example.com", "/files/*", Vec::new()),
    );
    project.rules = vec![Rule {
        id: "broken".to_owned(),
        name: "Broken".to_owned(),
        enabled: true,
        method: None,
        path: "/v1/*".to_owned(),
        conditions: vec![Condition {
            join: Join::And,
            field: Field::Cookie,
            name: Some("session".to_owned()),
            op: Op::Is,
            value: "secret-session".to_owned(),
        }],
        actions: vec![
            Action::ReplaceBody {
                text: "{\"refresh_token\":\"secret-refresh\"}".to_owned(),
            },
            Action::ChangeField {
                path: "user.cpf".to_owned(),
                value: "secret-cpf".to_owned(),
            },
        ],
    }];
    project.scenarios = vec![Scenario {
        name: "Down".to_owned(),
        choices: [("get-order".to_owned(), Choice::Mock("ready".to_owned()))].into(),
        unmatched: Unmatched::Pass,
        rules: RuleSet::Only("broken".to_owned()),
    }];
    fs::create_dir_all(folder.join("files")).unwrap();
    fs::write(
        folder.join("files/receipt.json"),
        "{\"senha\":\"secret-file\"}",
    )
    .unwrap();
    project.save(&folder).unwrap();

    let recording = Recording {
        version: VERSION,
        recorded_at_ms: 1_798_800_000_000,
        status: 200,
        headers: vec![pair("Content-Type", "application/json")],
        body: Some("{\"total\":2,\"id_token\":\"secret-body\"}".to_owned()),
        request: SavedRequest {
            method: "GET".to_owned(),
            target: "/v1/orders/7?access_token=secret-target&page=a+b".to_owned(),
            headers: vec![pair("Authorization", "secret-header")],
            body: None,
        },
    };
    recordings::save(&folder, "get-order", &recording).unwrap();
    (project, folder)
}

/// Every byte of a file or of a folder, as text.
fn written(path: &Path) -> String {
    if path.is_dir() {
        let entries = fs::read_dir(path).unwrap();
        entries
            .map(|entry| written(&entry.unwrap().path()))
            .collect()
    } else {
        fs::read_to_string(path).unwrap()
    }
}

#[test]
fn a_folder_is_a_project_with_its_secrets_hidden() {
    let scratch = Scratch::new("folder");
    let (project, folder) = sample(&scratch);
    let before = written(&folder);
    let to = scratch.0.join("Copy.mockeca");

    let count = export(&project, &folder, Format::Folder, Include::default(), &to).unwrap();

    assert_eq!(count, 2);
    let copy = Project::load(&to).unwrap();
    assert_eq!(copy.endpoints["get-order"].mocks.len(), 2);
    assert_eq!((copy.rules.len(), copy.scenarios.len()), (1, 1));
    assert_eq!(recordings::list(&to, "get-order").len(), 1);
    assert!(!written(&to).contains("secret-"));
    assert!(written(&to).contains("(hidden)"));
    assert_eq!(written(&folder), before);
}

#[test]
fn what_is_left_out_of_a_folder_is_not_pointed_at() {
    let scratch = Scratch::new("less");
    let (project, folder) = sample(&scratch);
    let to = scratch.0.join("Copy.mockeca");
    let include = Include {
        recordings: false,
        mocks: false,
        rules: false,
        scenarios: true,
    };

    export(&project, &folder, Format::Folder, include, &to).unwrap();

    let copy = Project::load(&to).unwrap();
    let order = &copy.endpoints["get-order"];
    assert!(order.mocks.is_empty());
    assert_eq!(order.respond, Respond::None { delay_ms: 20 });
    assert!(copy.rules.is_empty());
    assert!(copy.scenarios[0].choices.is_empty());
    assert_eq!(copy.scenarios[0].rules, RuleSet::None);
    assert!(!to.join("files").exists());
    assert!(recordings::list(&to, "get-order").is_empty());
}

#[test]
fn a_folder_is_never_written_over_what_is_there() {
    let scratch = Scratch::new("taken");
    let (project, folder) = sample(&scratch);
    let to = |path: &Path| export(&project, &folder, Format::Folder, Include::default(), path);
    let other = scratch.0.join("Other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("note.txt"), "mine").unwrap();

    assert!(matches!(to(&other), Err(ExportError::Taken)));
    assert!(matches!(to(&folder), Err(ExportError::Taken)));
    assert!(matches!(
        to(&folder.join("In.mockeca")),
        Err(ExportError::Inside)
    ));
    assert_eq!(written(&other), "mine");
    for format in [Format::Har, Format::OpenApi] {
        let own = folder.join("project.json");
        let refused = export(&project, &folder, format, Include::default(), &own);
        assert!(matches!(refused, Err(ExportError::Inside)));
    }
    assert!(Project::load(&folder).is_ok());
    // An empty folder is nothing to lose.
    let empty = scratch.0.join("Empty.mockeca");
    fs::create_dir_all(&empty).unwrap();
    assert!(to(&empty).is_ok());
}

#[test]
fn a_har_has_the_recordings_and_is_read_back() {
    let scratch = Scratch::new("har");
    let (project, folder) = sample(&scratch);
    let to = scratch.0.join("Corner.har");

    let count = export(&project, &folder, Format::Har, Include::default(), &to).unwrap();

    assert_eq!(count, 1);
    let text = written(&to);
    assert!(!text.contains("secret-"));
    assert!(text.contains("\"2027-01-01T"));
    assert!(text.contains("\"value\": \"a b\""));
    let found = import::read(Source::Har, &text, &Mask::default()).unwrap();
    let item = &found.items[0];
    assert_eq!(
        (
            item.method.as_str(),
            item.host.as_deref(),
            item.path.as_str()
        ),
        ("GET", Some("api.example.com"), "/v1/orders/7")
    );
    assert_eq!(item.responses[0].status, Some(200));

    recordings::remove_all(&folder, "get-order").unwrap();
    let none = export(&project, &folder, Format::Har, Include::default(), &to);
    assert!(matches!(none, Err(ExportError::NoRecordings)));
}

#[test]
fn a_description_has_the_examples_and_is_read_back() {
    let scratch = Scratch::new("openapi");
    let (project, folder) = sample(&scratch);
    let to = scratch.0.join("Corner.openapi.json");

    let count = export(&project, &folder, Format::OpenApi, Include::default(), &to).unwrap();

    assert_eq!(count, 2);
    let text = written(&to);
    assert!(!text.contains("secret-"));
    assert!(text.contains("\"title\": \"Corner\""));
    // The order of the keys of a body is kept.
    assert!(text.contains("{ \"z\": 1, \"password\": \"(hidden)\" }"));
    let found = import::read(Source::OpenApi, &text, &Mask::default()).unwrap();
    let items: Vec<_> = found
        .items
        .iter()
        .map(|item| {
            let statuses: Vec<_> = item
                .responses
                .iter()
                .filter_map(|mock| mock.status)
                .collect();
            (item.host.as_deref().unwrap(), item.path.as_str(), statuses)
        })
        .collect();
    assert_eq!(
        items,
        [
            ("cdn.example.com", "/files/:rest", vec![]),
            ("api.example.com", "/v1/orders/:id", vec![200, 200, 201]),
        ]
    );
    let empty = export(
        &Project::default(),
        &folder,
        Format::OpenApi,
        Include::default(),
        &to,
    );
    assert!(matches!(empty, Err(ExportError::NoEndpoints)));
}
