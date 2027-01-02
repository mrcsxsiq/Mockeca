//! Scenarios as the table changes them.

use mockeca_core::{
    next::Unusable,
    project::{Choice, Project, RuleSet, Unmatched},
};

fn names(project: &Project) -> Vec<&str> {
    let names = project.scenarios.iter();
    names.map(|scenario| scenario.name.as_str()).collect()
}

#[test]
fn scenarios_are_added_and_copied_under_names_of_their_own() {
    let mut project = Project::default();

    assert_eq!(project.new_scenario("New scenario"), "New scenario");
    assert_eq!(project.new_scenario("New scenario"), "New scenario 2");
    assert_eq!(project.new_scenario("New scenario"), "New scenario 3");
    let copy = project.duplicate_scenario("New scenario", "New scenario (copy)");

    assert_eq!(copy.as_deref(), Ok("New scenario (copy)"));
    assert_eq!(
        names(&project),
        [
            "New scenario",
            "New scenario (copy)",
            "New scenario 2",
            "New scenario 3"
        ]
    );
    assert_eq!(
        project.duplicate_scenario("Nothing", "Copy"),
        Err(Unusable::Gone)
    );
}

#[test]
fn a_scenario_is_renamed_and_changed_in_place() {
    let mut project = Project::default();
    project.new_scenario("One");
    project.new_scenario("Two");
    let mut changed = project.scenarios[0].clone();
    changed.name = "  Offline  ".to_owned();
    changed
        .choices
        .insert("get-orders".to_owned(), Choice::NoConnection);
    changed
        .choices
        .insert("get-coupons".to_owned(), Choice::Real);
    changed.rules = RuleSet::None;
    changed.unmatched = Unmatched::Drop;

    project.set_scenario("One", changed.clone()).unwrap();

    assert_eq!(names(&project), ["Offline", "Two"]);
    let written = &project.scenarios[0];
    // What is left to the server is not written.
    assert_eq!(written.choices.keys().collect::<Vec<_>>(), ["get-orders"]);
    assert_eq!(
        (&written.rules, &written.unmatched),
        (&RuleSet::None, &Unmatched::Drop)
    );

    changed.name = "Two".to_owned();
    assert_eq!(
        project.set_scenario("Offline", changed.clone()),
        Err(Unusable::Named("Two".to_owned()))
    );
    changed.name = " ".to_owned();
    assert_eq!(
        project.set_scenario("Offline", changed.clone()),
        Err(Unusable::NoName)
    );
    assert_eq!(project.set_scenario("One", changed), Err(Unusable::Gone));

    project.remove_scenario("Offline").unwrap();
    assert_eq!(names(&project), ["Two"]);
    assert_eq!(project.remove_scenario("Offline"), Err(Unusable::Gone));
}
