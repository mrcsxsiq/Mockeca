//! Changing a project from the screens that edit it.

use std::{fs, path::PathBuf};

use mockeca_core::{
    next::{Answer, Unusable},
    project::{
        Chance, Choice, Endpoint, Match, Project, Respond, RuleSet, Scenario, Step, Stops,
        Unmatched,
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

/// An endpoint with the responses `one` and `two`.
fn project() -> Project {
    let mut project = Project::default();
    project
        .endpoints
        .insert("get-orders".to_owned(), endpoint("/orders"));
    for name in ["One", "Two"] {
        project.new_mock("get-orders", name).unwrap();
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
    assert_eq!(project.new_mock("nothing", "One"), Err(Unusable::Gone));
    // Two of one name are told apart.
    assert_eq!(project.new_mock("get-orders", "One").unwrap(), "one-2");
}
