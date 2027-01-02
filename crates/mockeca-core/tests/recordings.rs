//! Saving what the server sent, and making responses out of it (SPEC section 4).

use std::{fs, path::PathBuf, time::Instant};

use hudsucker::hyper::{HeaderMap, Method, header::HeaderValue};
use mockeca_core::{
    capture::{Answer, Kept, Message, Record},
    mask::Mask,
    next::Unusable,
    project::{Match, MockBody, Project, Respond},
    recordings::{self, Recording},
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("mockeca-recordings-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        Project::create(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.append(*name, HeaderValue::from_str(value).unwrap());
    }
    headers
}

fn message(pairs: &[(&'static str, &str)], body: &str) -> Message {
    Message {
        headers: headers(pairs),
        body: Kept::whole(body.to_owned().into()),
    }
}

/// A call that the server answered with `body`.
fn record(body: &str) -> Record {
    let mut record = Record::new(
        Method::POST,
        "https://api.example.test/session?token=1&access_token=secret".to_owned(),
        headers(&[("authorization", "Bearer secret")]),
        Instant::now(),
    );
    record.request.body = Kept::whole(r#"{"password": "secret"}"#.into());
    record.response = Some(Answer {
        status: 200,
        message: message(
            &[
                ("set-cookie", "session=secret"),
                ("location", "/done?access_token=secret"),
                ("content-length", "9"),
            ],
            body,
        ),
    });
    record
}

#[test]
fn nothing_secret_is_written() {
    let folder = Folder::new("secrets");
    let recording = Recording::of(&record(r#"{"refresh_token": "secret"}"#), &Mask::default());
    let id = recordings::save(&folder.0, "post-session", &recording.unwrap()).unwrap();

    let file = folder.0.join(".local/recordings/post-session");
    let written = fs::read_to_string(file.join(format!("{id}.json"))).unwrap();
    assert!(!written.contains("secret"), "{written}");
    assert!(written.contains("(hidden)"));
    assert!(!written.contains("content-length"));
    // Only this computer keeps them.
    let ignored = fs::read_to_string(folder.0.join(".gitignore")).unwrap();
    assert!(ignored.lines().any(|line| line == ".local/"));

    let read = recordings::read(&folder.0, "post-session", &id).unwrap();
    assert_eq!(read.status, 200);
    assert_eq!(read.request.method, "POST");
    assert_eq!(
        read.request.target,
        "/session?token=1&access_token=(hidden)"
    );
}

#[test]
fn only_what_the_server_sent_is_recorded() {
    let mask = Mask::default();

    let mut mocked = record("mock");
    let answer = mocked.response.as_mut().unwrap();
    answer
        .message
        .headers
        .insert("x-mockeca", HeaderValue::from_static("Empty list"));
    assert_eq!(Recording::of(&mocked, &mask), Err(Unusable::NotFromServer));
    // A rule may change what the server sent, which is kept aside.
    mocked.server = Some(Answer {
        status: 503,
        message: message(&[], "real"),
    });
    let recorded = Recording::of(&mocked, &mask).unwrap();
    assert_eq!(
        (recorded.status, recorded.body.as_deref()),
        (503, Some("real"))
    );

    let mut unanswered = record("");
    unanswered.response = None;
    assert_eq!(Recording::of(&unanswered, &mask), Err(Unusable::NoResponse));
    let mut binary = record("");
    binary.response.as_mut().unwrap().message.body = Kept::whole(vec![0xff, 0x00].into());
    assert_eq!(Recording::of(&binary, &mask), Err(Unusable::NotText));
}

#[test]
fn the_newest_come_first_and_the_oldest_go() {
    let folder = Folder::new("kept");
    let mut recording = Recording::of(&record("x"), &Mask::default()).unwrap();
    for time in 0..recordings::KEPT as u64 + 3 {
        recording.recorded_at_ms = 1000 + time;
        recordings::save(&folder.0, "get-orders", &recording).unwrap();
    }
    // Two in the same millisecond keep both.
    let again = recordings::save(&folder.0, "get-orders", &recording).unwrap();

    let listed = recordings::list(&folder.0, "get-orders");
    assert_eq!(listed.len(), recordings::KEPT);
    assert_eq!(listed[0].0, again);
    assert!(listed[0].1.recorded_at_ms >= listed[1].1.recorded_at_ms);
    assert_eq!(listed.last().unwrap().1.recorded_at_ms, 1004);

    recordings::remove(&folder.0, "get-orders", &again).unwrap();
    assert!(recordings::read(&folder.0, "get-orders", &again).is_none());
    recordings::remove_all(&folder.0, "get-orders").unwrap();
    assert!(recordings::list(&folder.0, "get-orders").is_empty());
    // An id never leads out of its folder.
    assert!(recordings::remove(&folder.0, "..", "project").is_err());
    assert!(recordings::remove(&folder.0, "get-orders", "../../project").is_err());
    assert!(folder.0.join("project.json").exists());
}

#[test]
fn a_new_endpoint_answers_with_its_response() {
    let mut project = Project::default();
    let recording = Recording::of(&record(r#"{"total": 0}"#), &Mask::default()).unwrap();

    let response = mockeca_core::project::Mock {
        id: String::new(),
        name: "With reviews".to_owned(),
        status: Some(201),
        delay_ms: 0,
        headers: Vec::new(),
        body: None,
        failure: None,
    };
    let (endpoint, mock) = project
        .new_endpoint("GET", "/v1/stores/:id/reviews?page=1", response.clone())
        .unwrap();

    let added = &project.endpoints[&endpoint];
    assert_eq!(added.path, "/v1/stores/:id/reviews");
    assert_eq!(added.host, None);
    assert_eq!(added.matching, Match::Path);
    assert!(matches!(&added.respond, Respond::Fixed { answer, .. } if *answer == mock));
    assert_eq!(
        project.new_endpoint("get", "/v1/stores/:id/reviews", response.clone()),
        Err(Unusable::Exists)
    );
    assert_eq!(
        project.new_endpoint("GET", "stores", response),
        Err(Unusable::Address)
    );

    let copy = project
        .mock_from(&endpoint, &recording, "Copy of recording")
        .unwrap();
    let added = &project.endpoints[&endpoint];
    let copy = added.mock(&copy).unwrap();
    assert_eq!(copy.status, Some(200));
    assert_eq!(
        copy.body,
        Some(MockBody::Text {
            text: r#"{"total": 0}"#.to_owned()
        })
    );
    // What answers stays.
    assert!(matches!(&added.respond, Respond::Fixed { answer, .. } if *answer == mock));
}
