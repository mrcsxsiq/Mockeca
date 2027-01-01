//! A project is a folder of small JSON files that people share through Git (SPEC section 11).

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use mockeca_core::{
    hosts::HostAction,
    project::{
        Chance, Choice, Endpoint, Host, Match, Mock, MockBody, Project, Respond, Scenario,
        Settings, Snapshot, Unmatched, VERSION, delete_endpoint, file_path,
    },
};

/// A folder of its own for each test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("mockeca-project-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("endpoints")).unwrap();
        Self(path)
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SETTINGS: &str = r#"{ "version": 1 }"#;

/// The example of SPEC section 11.
const ORDER: &str = r#"{
  "version": 1,
  "method": "GET",
  "host": "api.cornermarket.example",
  "path": "/v1/orders/:id",
  "match": { "by": "path" },
  "respond": { "mode": "fixed", "use": "on-the-way", "delayMs": 0 },
  "breakpoint": { "request": false, "response": false },
  "mocks": [
    {
      "id": "on-the-way",
      "name": "On the way",
      "status": 200,
      "delayMs": 0,
      "headers": [["Content-Type", "application/json; charset=utf-8"]],
      "body": { "type": "text", "text": "{\n  \"id\": \"{{path.id}}\",\n  \"status\": \"on_the_way\"\n}" }
    }
  ]
}"#;

fn mock(id: &str) -> Mock {
    Mock {
        id: id.to_owned(),
        name: id.to_owned(),
        status: Some(200),
        delay_ms: 0,
        headers: Vec::new(),
        body: Some(MockBody::Text {
            text: r#"{"price": 8.90, "id": 9007199254740993}"#.to_owned(),
        }),
        failure: None,
    }
}

fn endpoint(respond: Respond) -> Endpoint {
    Endpoint {
        version: VERSION,
        method: "GET".to_owned(),
        host: None,
        path: "/v1/products".to_owned(),
        matching: Match::Path,
        respond,
        breakpoint: Default::default(),
        mocks: vec![mock("empty")],
    }
}

fn project() -> Project {
    let settings = Settings {
        hosts: vec![Host {
            pattern: "api.cornermarket.example".to_owned(),
            action: HostAction::Read,
        }],
        unmatched: Unmatched::Error { status: 501 },
        ..Settings::default()
    };
    let choices = BTreeMap::from([("get-products".to_owned(), Choice::Mock("empty".to_owned()))]);
    Project {
        settings,
        endpoints: BTreeMap::from([(
            "get-products".to_owned(),
            endpoint(Respond::Real { delay_ms: 500 }),
        )]),
        rules: Vec::new(),
        scenarios: vec![Scenario {
            name: "Empty catalog".to_owned(),
            choices,
            unmatched: Unmatched::Pass,
            rules: Default::default(),
        }],
    }
}

/// The error of loading a folder with these files.
fn error_of(name: &str, files: &[(&str, &str)]) -> String {
    let folder = Folder::new(name);
    folder.write("project.json", SETTINGS);
    for (file, text) in files {
        folder.write(file, text);
    }
    Project::load(folder.path()).unwrap_err().to_string()
}

#[test]
fn a_saved_project_reads_back_and_saves_again_without_differences() {
    let folder = Folder::new("round-trip");
    let project = project();
    project.save(folder.path()).unwrap();
    let files = [
        "project.json",
        "endpoints/get-products.json",
        "rules.json",
        "scenarios.json",
        ".gitignore",
    ];
    let first: Vec<String> = files.iter().map(|file| folder.read(file)).collect();

    let loaded = Project::load(folder.path()).unwrap();
    loaded.save(folder.path()).unwrap();

    assert_eq!(loaded, project);
    let again: Vec<String> = files.iter().map(|file| folder.read(file)).collect();
    assert_eq!(first, again);
    assert!(first[1].starts_with("{\n  \"version\": 1,\n  \"method\""));
    assert!(first.iter().all(|text| text.ends_with('\n')));
    assert_eq!(first[4], ".local/\n");
}

#[test]
fn the_example_of_the_specification_loads() {
    let folder = Folder::new("example");
    folder.write("project.json", SETTINGS);
    folder.write("endpoints/get-v1-orders.json", ORDER);

    let project = Project::load(folder.path()).unwrap();

    let order = &project.endpoints["get-v1-orders"];
    assert_eq!(order.host.as_deref(), Some("api.cornermarket.example"));
    assert_eq!(order.respond.answers(), ["on-the-way"]);
    assert_eq!(order.mock("on-the-way").unwrap().status, Some(200));
}

#[test]
fn an_existing_gitignore_is_kept() {
    let folder = Folder::new("gitignore");
    folder.write(".gitignore", "*.bak");

    project().save(folder.path()).unwrap();

    assert_eq!(folder.read(".gitignore"), "*.bak\n.local/\n");
}

#[test]
fn a_typo_is_an_error_that_names_the_file() {
    let typo = ORDER.replace(
        "\"delayMs\": 0,\n      \"headers\"",
        "\"delayMS\": 0,\n      \"headers\"",
    );
    let error = error_of("typo", &[("endpoints/get-v1-orders.json", &typo)]);

    assert!(
        error.starts_with("endpoints/get-v1-orders.json: "),
        "{error}"
    );
    assert!(
        error.contains("delayMS") && error.contains("line"),
        "{error}"
    );
}

#[test]
fn a_version_that_is_not_known_is_refused() {
    let newer = ORDER.replacen("\"version\": 1", "\"version\": 2", 1);

    let error = error_of("version", &[("endpoints/get-v1-orders.json", &newer)]);
    let rules = error_of("rules-version", &[("rules.json", r#"{ "version": 2 }"#)]);

    assert!(error.contains("version 2 is not known"), "{error}");
    assert!(rules.starts_with("rules.json: version 2"), "{rules}");
}

#[test]
fn ids_must_point_to_something_and_percentages_fit() {
    let missing = ORDER.replace("\"use\": \"on-the-way\"", "\"use\": \"lost\"");
    let real = ORDER.replace("\"id\": \"on-the-way\"", "\"id\": \"real\"");
    let mut random = project();
    let chance = |percent| Chance {
        answer: "empty".to_owned(),
        percent,
    };
    random.endpoints.insert(
        "get-products".to_owned(),
        endpoint(Respond::Random {
            choices: vec![chance(60), chance(41)],
            delay_ms: 0,
        }),
    );
    let mut scenario = project();
    scenario.endpoints.clear();

    let missing = error_of("missing", &[("endpoints/a.json", &missing)]);
    let real = error_of("real", &[("endpoints/a.json", &real)]);
    let folder = Folder::new("refused");
    let random = random.save(folder.path()).unwrap_err().to_string();
    let scenario = scenario.save(folder.path()).unwrap_err().to_string();

    assert!(missing.contains("`lost`"), "{missing}");
    assert!(real.contains("means the real server"), "{real}");
    assert!(random.contains("more than 100"), "{random}");
    assert!(scenario.contains("`get-products`"), "{scenario}");
    assert!(!folder.path().join("project.json").exists());
}

#[test]
fn a_file_mock_cannot_leave_the_project() {
    let folder = Folder::new("files");
    folder.write("files/receipt.pdf", "%PDF");
    let outside = Folder::new("outside");
    outside.write("secret.txt", "secret");
    std::os::unix::fs::symlink(
        outside.path().join("secret.txt"),
        folder.path().join("files/link"),
    )
    .unwrap();

    assert!(file_path(folder.path(), "files/receipt.pdf").is_ok());
    for file in [
        "files/../project.json",
        "../secret.txt",
        "/etc/hosts",
        "files",
        "receipt.pdf",
        "files/link",
        "files/missing.pdf",
    ] {
        assert!(file_path(folder.path(), file).is_err(), "{file}");
    }

    let mut leaving = project();
    let products = leaving.endpoints.get_mut("get-products").unwrap();
    products.mocks[0].body = Some(MockBody::File {
        file: "files/link".to_owned(),
    });
    leaving.save(folder.path()).unwrap();
    let error = Project::load(folder.path()).unwrap_err().to_string();
    assert!(error.contains("through a link"), "{error}");
}

#[test]
fn changes_made_outside_are_noticed() {
    let folder = Folder::new("watch");
    project().save(folder.path()).unwrap();
    let before = Snapshot::of(folder.path());

    folder.write(".local/state.json", "{}");
    assert_eq!(Snapshot::of(folder.path()), before);

    folder.write("endpoints/get-products.json", ORDER);
    let changed = Snapshot::of(folder.path());
    assert_ne!(changed, before);

    delete_endpoint(folder.path(), "get-products").unwrap();
    delete_endpoint(folder.path(), "get-products").unwrap();
    assert_ne!(Snapshot::of(folder.path()), changed);
}

#[test]
fn a_new_endpoint_gets_an_id_that_is_free() {
    let mut project = project();

    let first = project.new_endpoint_id("GET", "/v1/orders/:id");
    project
        .endpoints
        .insert(first.clone(), endpoint(Respond::default()));

    assert_eq!(first, "get-v1-orders-id");
    assert_eq!(
        project.new_endpoint_id("GET", "/v1/orders/:id"),
        "get-v1-orders-id-2"
    );
}

#[test]
fn a_rule_that_cannot_run_is_refused() {
    let rules = |when: &str, status: u16| {
        format!(
            r#"{{"version": 1, "rules": [{{"id": "r", "name": "R", "path": "*",
                 "when": [{when}], "then": [{{"do": "setStatus", "status": {status}}}]}}]}}"#
        )
    };
    let expression = rules(
        r#"{"field": "query", "name": "page", "op": "matches", "value": "("}"#,
        500,
    );

    let expression = error_of("expression", &[("rules.json", &expression)]);
    let status = error_of("status", &[("rules.json", &rules("", 42))]);

    assert!(expression.contains("cannot be read"), "{expression}");
    assert!(status.contains("42, which is not one"), "{status}");
}

#[test]
fn the_order_of_headers_and_repeated_names_survive_saving() {
    let folder = Folder::new("headers");
    let mut project = project();
    let headers: Vec<(String, String)> = [
        ("Set-Cookie", "theme=light"),
        ("Cache-Control", "no-store"),
        ("set-cookie", "page=2"),
        ("Set-Cookie", "theme=light"),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .into();
    let endpoint = project.endpoints.get_mut("get-products").unwrap();
    endpoint.mocks[0].headers.clone_from(&headers);

    project.save(folder.path()).unwrap();
    let loaded = Project::load(folder.path()).unwrap();

    assert_eq!(loaded.endpoints["get-products"].mocks[0].headers, headers);
}
