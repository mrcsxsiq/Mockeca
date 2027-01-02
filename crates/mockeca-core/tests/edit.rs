//! Changing a project from the screens that edit it.

use std::{fs, path::PathBuf};

use mockeca_core::{
    edit::Content,
    next::{Answer, Unusable},
    project::{
        self, Chance, Choice, Endpoint, Failure, Match, Mock, MockBody, Project, Respond, RuleSet,
        Scenario, SequenceEnd, Step, Stops, Unmatched,
    },
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("mockeca-edit-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn endpoint(path: &str) -> Endpoint {
    Endpoint {
        version: 1,
        method: "GET".to_owned(),
        host: None,
        path: path.to_owned(),
        matching: Match::Path,
        respond: Respond::default(),
        breakpoint: Stops::default(),
        mocks: Vec::new(),
    }
}

/// An empty JSON response.
fn response(name: &str) -> Mock {
    Mock {
        id: String::new(),
        name: name.to_owned(),
        status: Some(200),
        delay_ms: 0,
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body: Some(MockBody::Text {
            text: "{}".to_owned(),
        }),
        failure: None,
    }
}

/// An endpoint with the responses `one` and `two`.
fn project() -> Project {
    let mut project = Project::default();
    project
        .endpoints
        .insert("get-orders".to_owned(), endpoint("/orders"));
    for name in ["One", "Two"] {
        project.add_response("get-orders", response(name)).unwrap();
    }
    project
}

fn scenario(mock: &str) -> Scenario {
    Scenario {
        name: "Down".to_owned(),
        unmatched: Unmatched::default(),
        rules: RuleSet::Project,
        choices: [("get-orders".to_owned(), Choice::Mock(mock.to_owned()))].into(),
    }
}

#[test]
fn what_is_changed_on_the_screen_is_written_to_the_folder() {
    let folder = Folder::new("write");
    let mut before = project();
    before.scenarios = vec![scenario("one")];
    before.save(&folder.0).unwrap();

    let mut after = before.clone();
    let stops = Stops {
        request: true,
        response: false,
    };
    after
        .set_request("get-orders", "POST", " /v2/orders ", Match::Path, stops)
        .unwrap();
    after
        .set_answer("get-orders", &Answer::Mock("one".to_owned()))
        .unwrap();
    after.save_changes(&before, &folder.0).unwrap();

    let read = Project::load(&folder.0).unwrap();
    let changed = &read.endpoints["get-orders"];
    assert_eq!(changed.method, "POST");
    assert_eq!(changed.path, "/v2/orders");
    assert!(changed.breakpoint.request);
    assert_eq!(changed.own_answer(), Answer::Mock("one".to_owned()));

    let mut removed = after.clone();
    removed.remove_endpoint("get-orders").unwrap();
    removed.save_changes(&after, &folder.0).unwrap();

    let read = Project::load(&folder.0).unwrap();
    assert!(read.endpoints.is_empty());
    assert!(read.scenarios[0].choices.is_empty());
}

#[test]
fn a_removed_response_leaves_nothing_that_points_to_it() {
    let folder = Folder::new("remove");
    let mut project = project();
    project.scenarios = vec![scenario("one")];
    project
        .set_answer("get-orders", &Answer::Mock("one".to_owned()))
        .unwrap();

    project.remove_mock("get-orders", "one").unwrap();

    let left = &project.endpoints["get-orders"];
    assert_eq!(left.own_answer(), Answer::Unmatched);
    assert_eq!(left.mocks.len(), 1);
    assert!(project.scenarios[0].choices.is_empty());
    // What is written can be read again.
    project.save(&folder.0).unwrap();
    assert_eq!(Project::load(&folder.0).unwrap(), project);
}

#[test]
fn a_removed_response_leaves_the_other_steps_and_chances() {
    let steps = ["one", "two"].map(|answer| Step {
        answer: answer.to_owned(),
        times: 1,
    });
    let choices = ["one", "two"].map(|answer| Chance {
        answer: answer.to_owned(),
        percent: 50,
    });
    let modes = [
        Respond::Sequence {
            steps: steps.to_vec(),
            end: Default::default(),
            delay_ms: 7,
        },
        Respond::Random {
            choices: choices.to_vec(),
            delay_ms: 7,
        },
    ];
    for mode in modes {
        let mut project = project();
        project.endpoints.get_mut("get-orders").unwrap().respond = mode;

        project.remove_mock("get-orders", "one").unwrap();
        let respond = &project.endpoints["get-orders"].respond;
        assert_eq!(respond.answers(), ["two"]);

        project.remove_mock("get-orders", "two").unwrap();
        let respond = &project.endpoints["get-orders"].respond;
        assert_eq!(*respond, Respond::None { delay_ms: 7 });
    }
}

#[test]
fn what_is_gone_is_not_changed() {
    let mut project = project();
    let gone = Err(Unusable::Gone);

    assert_eq!(project.remove_endpoint("nothing"), gone);
    assert_eq!(project.remove_mock("get-orders", "three"), gone);
    assert_eq!(project.set_answer("nothing", &Answer::Real), gone);
    assert_eq!(
        project.add_response("nothing", response("One")),
        Err(Unusable::Gone)
    );
    // Two of one name are told apart.
    assert_eq!(
        project.add_response("get-orders", response("One")).unwrap(),
        "one-2"
    );
}

#[test]
fn a_sequence_and_a_random_answer_are_set_and_checked() {
    let folder = Folder::new("modes");
    let mut project = project();
    *project
        .endpoints
        .get_mut("get-orders")
        .unwrap()
        .respond
        .delay_ms_mut() = 500;

    let steps = vec![Step {
        answer: "one".to_owned(),
        times: 2,
    }];
    project
        .set_sequence("get-orders", steps.clone(), SequenceEnd::Restart)
        .unwrap();
    let respond = &project.endpoints["get-orders"].respond;
    assert_eq!(
        *respond,
        Respond::Sequence {
            steps,
            end: SequenceEnd::Restart,
            delay_ms: 500
        }
    );
    project.save(&folder.0).unwrap();

    let choices = vec![
        Chance {
            answer: "one".to_owned(),
            percent: 80,
        },
        Chance {
            answer: "two".to_owned(),
            percent: 30,
        },
    ];
    project.set_random("get-orders", choices).unwrap();
    // More than a hundred cannot be saved.
    assert!(project.save(&folder.0).is_err());
}

#[test]
fn a_response_changes_what_it_is_made_of() {
    let folder = Folder::new("content");
    let mut project = project();
    project.save(&folder.0).unwrap();
    let outside = folder.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("receipt.pdf"), "first").unwrap();

    let file = project::add_file(&folder.0, &outside.join("receipt.pdf")).unwrap();
    assert_eq!(file, "files/receipt.pdf");
    // The same again is the same file, and another of its name is kept beside it.
    assert_eq!(
        project::add_file(&folder.0, &outside.join("receipt.pdf")).unwrap(),
        file
    );
    fs::write(outside.join("receipt.pdf"), "second").unwrap();
    assert_eq!(
        project::add_file(&folder.0, &outside.join("receipt.pdf")).unwrap(),
        "files/receipt-2.pdf"
    );
    assert!(project::add_file(&folder.0, &outside.join("missing")).is_err());

    let content = Content::File {
        file: file.clone(),
        content_type: "application/pdf".to_owned(),
    };
    project.set_content("get-orders", "one", content).unwrap();
    let mock = project.endpoints["get-orders"].mock("one").unwrap();
    assert_eq!(mock.body, Some(MockBody::File { file }));
    assert_eq!(
        mock.headers,
        [("content-type".to_owned(), "application/pdf".to_owned())]
    );
    project.save(&folder.0).unwrap();

    let dropped = Content::Failure(Failure::Timeout);
    project.set_content("get-orders", "one", dropped).unwrap();
    let mock = project.endpoints["get-orders"].mock("one").unwrap();
    assert_eq!((mock.status, &mock.body), (None, &None));
    assert_eq!(mock.failure, Some(Failure::Timeout));

    project
        .set_content("get-orders", "one", Content::Json)
        .unwrap();
    let mock = project.endpoints["get-orders"].mock("one").unwrap();
    assert_eq!((mock.status, mock.failure), (Some(200), None));
    assert_eq!(
        mock.body,
        Some(MockBody::Text {
            text: "{}".to_owned()
        })
    );
    project.save(&folder.0).unwrap();
}
