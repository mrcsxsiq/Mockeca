//! Rules as the screen changes them, and as its tester tries them.

use std::time::Instant;

use hudsucker::hyper::{HeaderMap, Method};
use mockeca_core::{
    capture::{Answer, Kept, Message, Record},
    next::Unusable,
    project::{Action, Condition, Field, Join, Op, Project, RuleSet, Scenario},
    rules::{self, Reason},
};

fn answered(url: &str, status: u16, body: &'static str) -> Record {
    let mut record = Record::new(
        Method::GET,
        url.to_owned(),
        HeaderMap::new(),
        Instant::now(),
    );
    record.response = Some(Answer {
        status,
        message: Message {
            headers: HeaderMap::new(),
            body: Kept::whole(body.into()),
        },
    });
    record
}

fn ids(project: &Project) -> Vec<&str> {
    project.rules.iter().map(|rule| rule.id.as_str()).collect()
}

#[test]
fn a_new_rule_is_off_until_the_user_turns_it_on() {
    let mut project = Project::default();

    let first = project.new_rule("New rule");
    let second = project.new_rule("New rule");

    assert_eq!(ids(&project), [first.as_str(), second.as_str()]);
    assert_ne!(first, second);
    assert!(project.rules.iter().all(|rule| !rule.enabled));
}

#[test]
fn a_rule_moves_and_is_changed_in_place() {
    let mut project = Project::default();
    let first = project.new_rule("One");
    let second = project.new_rule("Two");
    let third = project.new_rule("Three");

    project.move_rule(&third, 0).unwrap();
    assert_eq!(ids(&project), [&third, &first, &second]);
    project.move_rule(&third, 9).unwrap();
    assert_eq!(ids(&project), [&first, &second, &third]);

    let mut changed = project.rules[1].clone();
    changed.enabled = true;
    changed.name = "Catalog down".to_owned();
    project.set_rule(changed.clone()).unwrap();

    assert_eq!(project.rules[1], changed);
    assert_eq!(ids(&project), [&first, &second, &third]);
    changed.id = "no-such-rule".to_owned();
    assert_eq!(project.set_rule(changed), Err(Unusable::Gone));
}

#[test]
fn a_rule_that_a_scenario_names_stays() {
    let mut project = Project::default();
    let named = project.new_rule("One");
    let free = project.new_rule("Two");
    project.scenarios.push(Scenario {
        name: "Offline".to_owned(),
        choices: Default::default(),
        rules: RuleSet::Only(named.clone()),
        unmatched: Default::default(),
    });

    assert_eq!(
        project.remove_rule(&named),
        Err(Unusable::InScenario("Offline".to_owned()))
    );
    project.remove_rule(&free).unwrap();
    assert_eq!(ids(&project), [&named]);
}

#[test]
fn the_tester_says_why_not_or_what_the_app_would_get() {
    let mut project = Project::default();
    project.new_rule("Catalog down");
    let mut rule = project.rules[0].clone();
    rule.actions.push(Action::ReplaceBody {
        text: r#"{"error":true}"#.to_owned(),
    });
    let ok = answered("http://shop.example/v1/products?page=2", 200, r#"{"a":1}"#);

    // A rule that is off is tried like any other.
    let trial = rules::try_on(&rule, &ok).unwrap();
    assert_eq!(trial.reason, None);
    assert_eq!(
        (trial.status, trial.body.as_deref()),
        (200, Some(r#"{"a":1}"#))
    );
    assert_eq!(trial.outcome.status, Some(500));
    assert_eq!(trial.outcome.body.as_deref(), Some(r#"{"error":true}"#));

    let missing = answered("http://shop.example/v1/products", 404, "{}");
    let trial = rules::try_on(&rule, &missing).unwrap();
    assert_eq!(trial.reason, Some(Reason::Status(404)));
    assert_eq!(trial.outcome, rules::Outcome::default());

    rule.conditions.push(Condition {
        join: Join::And,
        field: Field::Query,
        name: Some("page".to_owned()),
        op: Op::Is,
        value: "1".to_owned(),
    });
    let trial = rules::try_on(&rule, &ok).unwrap();
    assert_eq!(trial.reason, Some(Reason::Parameter("page".to_owned())));

    let unanswered = Record::new(
        Method::GET,
        "http://shop.example/".to_owned(),
        HeaderMap::new(),
        Instant::now(),
    );
    assert_eq!(rules::try_on(&rule, &unanswered), None);
}

#[test]
fn the_tester_looks_at_the_answer_of_before_the_rules() {
    let mut project = Project::default();
    project.new_rule("Catalog down");
    let mut changed = answered("http://shop.example/v1/products", 500, "{}");
    changed.server = answered("http://shop.example/", 200, r#"{"a":1}"#).response;

    let trial = rules::try_on(&project.rules[0], &changed).unwrap();

    assert_eq!((trial.status, trial.reason), (200, None));
}
