//! Who answers a request (SPEC section 3, step 4), and what has been counted since the project
//! was opened. No network here: the proxy asks, then does what it is told.

use std::collections::{HashMap, HashSet};

use crate::{
    capture::Record,
    dynamic,
    mask::Mask,
    matching::{Call, Found, Matcher},
    next::{Answer, Next, Unusable},
    project::{
        Chance, Choice, Endpoint, Mock, Project, REAL, Respond, RuleSet, Scenario, SequenceEnd,
        Step, Unmatched,
    },
    rules::Rules,
};

/// What answers a request, short of an answer given at a breakpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Server,
    Mock(Box<Mock>),
    /// The "server error" choice of a scenario.
    ServerError,
    /// The "no connection" choice of a scenario.
    NoConnection,
    /// The "stop at breakpoint" choice of a scenario.
    Breakpoint,
    /// No mock: the unmatched policy, which may well be to pass.
    Unmatched(Unmatched),
}

/// The level that made the choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A response picked for this one call at a popup.
    Popup,
    DeviceScenario(String),
    Scenario(String),
    Endpoint,
    Unmatched,
}

/// The scenarios in force for a request, by name.
#[derive(Debug, Clone, Copy, Default)]
pub struct InForce<'a> {
    /// Of the device that sent it, when it has its own.
    pub device: Option<&'a str>,
    /// The active one of the project.
    pub active: Option<&'a str>,
}

/// What a project holds and what it does right now, for a screen to show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub endpoints: usize,
    /// Endpoints that something other than the server answers right now.
    pub mocked: usize,
    pub rules: usize,
    /// Names, in the order of the project.
    pub scenarios: Vec<String>,
    /// The policy in force: that of the active scenario, or else that of the project.
    pub unmatched: Unmatched,
}

/// The project in use. An empty one lets everything through to the server.
#[derive(Debug, Default)]
pub struct Session {
    project: Project,
    matcher: Matcher,
    rules: Rules,
    /// How many calls each endpoint, or path without one, has had.
    calls: HashMap<String, u32>,
    /// Mocks meant for one use that have had it, as endpoint and mock.
    used: HashSet<(String, String)>,
    /// Mocks that have been chosen at least once, as endpoint and mock.
    served: HashSet<(String, String)>,
    /// How many answers the sequence of an endpoint has given. Calls that a scenario answers
    /// do not move it.
    steps: HashMap<String, u32>,
}

impl Session {
    pub fn new(project: Project) -> Self {
        let mut session = Self::default();
        session.replace(project);
        session
    }

    /// Takes a new version of the project. What was counted or used stays for the endpoints
    /// that did not change.
    pub fn replace(&mut self, project: Project) {
        let old = &self.project.endpoints;
        let same = |id: &String| old.get(id) == project.endpoints.get(id);
        self.calls.retain(|id, _| same(id));
        self.used.retain(|(id, _)| same(id));
        self.served.retain(|(id, _)| same(id));
        self.steps.retain(|id, _| same(id));
        self.matcher = Matcher::new(&project.endpoints);
        self.rules = Rules::new(&project.rules);
        self.project = project;
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub fn set_unmatched(&mut self, unmatched: Unmatched) {
        self.project.settings.unmatched = unmatched;
    }

    /// What the project does with `active` as its scenario.
    pub fn summary(&self, active: Option<&str>) -> Summary {
        let project = &self.project;
        let mut scenarios = project.scenarios.iter();
        let active = active.and_then(|name| scenarios.find(|scenario| scenario.name == name));
        let mocked = project.endpoints.iter().filter(|(id, endpoint)| {
            if let Some(scenario) = active {
                return !matches!(scenario.choices.get(*id), None | Some(Choice::Real));
            }
            match &endpoint.respond {
                Respond::Fixed { answer, .. } => answer != REAL,
                Respond::Sequence { .. } | Respond::Random { .. } => true,
                Respond::None { .. } | Respond::Real { .. } => false,
            }
        });
        let unmatched = active.map_or(&project.settings.unmatched, |scenario| &scenario.unmatched);
        Summary {
            endpoints: project.endpoints.len(),
            mocked: mocked.count(),
            rules: project.rules.len(),
            scenarios: project
                .scenarios
                .iter()
                .map(|scenario| scenario.name.clone())
                .collect(),
            unmatched: unmatched.clone(),
        }
    }

    /// The rules that are on: those the scenario in force asks for, or else the project's.
    pub fn rule_set(&self, in_force: InForce) -> RuleSet {
        let scenarios = &self.project.scenarios;
        [in_force.device, in_force.active]
            .into_iter()
            .flatten()
            .find_map(|name| scenarios.iter().find(|scenario| scenario.name == name))
            .map_or(RuleSet::Project, |scenario| scenario.rules.clone())
    }

    pub fn endpoint(&self, id: &str) -> Option<&Endpoint> {
        self.project.endpoints.get(id)
    }

    /// What answers the next call like `record`. A mock for one use that has had it is no
    /// longer the answer.
    pub fn next(&self, record: &Record, scenario: Option<&str>) -> Result<Next, Unusable> {
        let mut next = self.project.next(record, scenario)?;
        if next.once
            && let (Some(id), Answer::Mock(mock)) = (&next.endpoint, &next.answer)
            && self.used.contains(&(id.clone(), mock.clone()))
        {
            next.answer = Answer::Unmatched;
            next.once = false;
        }
        Ok(next)
    }

    /// What is hidden when something leaves the memory, with the names the project adds.
    pub fn mask(&self) -> Mask {
        Mask::with(&self.project.settings.mask)
    }

    pub fn needs_body(&self, method: &str, host: &str, path: &str) -> bool {
        self.matcher.needs_body(method, host, path)
    }

    pub fn find(&self, call: &Call) -> Option<Found> {
        self.matcher.find(call)
    }

    /// Counts a call, and says which one it is, from 1.
    pub fn count(&mut self, key: &str) -> u32 {
        let calls = self.calls.entry(key.to_owned()).or_default();
        *calls += 1;
        *calls
    }

    /// The mocks that nothing has chosen, with their endpoint and its id.
    pub fn unused(&self) -> impl Iterator<Item = (&String, &Endpoint, &Mock)> {
        self.project.endpoints.iter().flat_map(|(id, endpoint)| {
            endpoint
                .mocks
                .iter()
                .filter(|mock| !self.served.contains(&(id.clone(), mock.id.clone())))
                .map(move |mock| (id, endpoint, mock))
        })
    }

    /// Takes the sequence of an endpoint back to its first step.
    pub fn restart_sequence(&mut self, endpoint: &str) {
        self.steps.remove(endpoint);
    }

    /// The first level that has a choice for this endpoint wins: the scenario of the device,
    /// the active scenario, the endpoint's own mode and then the unmatched policy.
    pub fn choose(&mut self, endpoint: Option<&str>, in_force: InForce) -> (Reply, Source) {
        let (reply, source) = self.decide(endpoint, in_force);
        if let (Some(id), Reply::Mock(mock)) = (endpoint, &reply) {
            self.served.insert((id.to_owned(), mock.id.clone()));
        }
        (reply, source)
    }

    fn decide(&mut self, endpoint: Option<&str>, in_force: InForce) -> (Reply, Source) {
        let named = |name: Option<&str>| {
            let scenarios = &self.project.scenarios;
            name.and_then(|name| scenarios.iter().find(|scenario| scenario.name == name))
        };
        if let Some(scenario) = named(in_force.device) {
            let source = Source::DeviceScenario(scenario.name.clone());
            return (self.by_scenario(scenario, endpoint), source);
        }
        if let Some(scenario) = named(in_force.active) {
            let source = Source::Scenario(scenario.name.clone());
            return (self.by_scenario(scenario, endpoint), source);
        }

        let unmatched = Reply::Unmatched(self.project.settings.unmatched.clone());
        let Some((id, endpoint)) = endpoint.and_then(|id| self.project.endpoints.get_key_value(id))
        else {
            return (unmatched, Source::Unmatched);
        };
        let reply = match &endpoint.respond {
            Respond::None { .. } => None,
            Respond::Real { .. } => Some(Reply::Server),
            Respond::Fixed { answer, once, .. } => {
                let spent = *once && !self.used.insert((id.clone(), answer.clone()));
                (!spent).then(|| reply_of(endpoint, answer))
            }
            Respond::Sequence { steps, end, .. } => {
                let given = self.steps.entry(id.clone()).or_default();
                let answer = step_for(steps, *end, *given);
                *given = given.saturating_add(1);
                Some(reply_of(endpoint, answer))
            }
            Respond::Random { choices, .. } => {
                Some(reply_of(endpoint, chance_for(choices, dynamic::below(100))))
            }
        };
        match reply {
            Some(reply) => (reply, Source::Endpoint),
            None => (unmatched, Source::Unmatched),
        }
    }

    /// In a scenario, an endpoint left alone means the real server.
    fn by_scenario(&self, scenario: &Scenario, endpoint: Option<&str>) -> Reply {
        let Some(id) = endpoint else {
            return Reply::Unmatched(scenario.unmatched.clone());
        };
        match scenario.choices.get(id) {
            None | Some(Choice::Real) => Reply::Server,
            Some(Choice::Mock(mock)) => self
                .endpoint(id)
                .map_or(Reply::Server, |endpoint| reply_of(endpoint, mock)),
            Some(Choice::ServerError) => Reply::ServerError,
            Some(Choice::NoConnection) => Reply::NoConnection,
            Some(Choice::Breakpoint) => Reply::Breakpoint,
        }
    }
}

/// The `use` of a sequence that has already given `given` answers.
fn step_for(steps: &[Step], end: SequenceEnd, given: u32) -> &str {
    let total = steps.iter().map(|step| u64::from(step.times)).sum::<u64>();
    let mut position = u64::from(given);
    if end == SequenceEnd::Restart && total > 0 {
        position %= total;
    }
    for step in steps {
        let times = u64::from(step.times);
        if position < times {
            return &step.answer;
        }
        position -= times;
    }
    // Past the end, it stays on the last step.
    steps.last().map_or(REAL, |step| &step.answer)
}

/// The `use` that a number from 0 to 99 falls on. What the percentages leave is the server.
fn chance_for(choices: &[Chance], drawn: usize) -> &str {
    let mut upto = 0;
    for choice in choices {
        upto += usize::from(choice.percent);
        if drawn < upto {
            return &choice.answer;
        }
    }
    REAL
}

/// The reply that a `use` of an endpoint names.
fn reply_of(endpoint: &Endpoint, answer: &str) -> Reply {
    if answer == REAL {
        return Reply::Server;
    }
    endpoint
        .mock(answer)
        .map_or(Reply::Server, |mock| Reply::Mock(Box::new(mock.clone())))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::project::{Match, Settings, Stops, VERSION};

    fn mock(id: &str) -> Mock {
        Mock {
            id: id.to_owned(),
            name: id.to_owned(),
            status: None,
            delay_ms: 0,
            headers: Vec::new(),
            body: None,
            failure: None,
        }
    }

    fn endpoint(respond: Respond) -> Endpoint {
        Endpoint {
            version: VERSION,
            method: "GET".to_owned(),
            host: None,
            path: "/v1/orders".to_owned(),
            matching: Match::Path,
            respond,
            breakpoint: Stops::default(),
            mocks: vec![mock("empty"), mock("canceled")],
        }
    }

    fn fixed(answer: &str, once: bool) -> Respond {
        Respond::Fixed {
            answer: answer.to_owned(),
            once,
            delay_ms: 0,
        }
    }

    fn scenario(name: &str, choices: &[(&str, Choice)]) -> Scenario {
        let choices = choices
            .iter()
            .map(|(id, choice)| ((*id).to_owned(), choice.clone()));
        Scenario {
            name: name.to_owned(),
            choices: choices.collect(),
            unmatched: Unmatched::Drop,
            rules: Default::default(),
        }
    }

    fn session(respond: Respond) -> Session {
        let mock = |id: &str| Choice::Mock(id.to_owned());
        Session::new(Project {
            settings: Settings {
                unmatched: Unmatched::Error { status: 501 },
                ..Settings::default()
            },
            endpoints: BTreeMap::from([("orders".to_owned(), endpoint(respond))]),
            rules: Vec::new(),
            scenarios: vec![
                scenario("Canceled", &[("orders", mock("canceled"))]),
                scenario("Untouched", &[]),
            ],
        })
    }

    fn mocked(id: &str) -> Reply {
        Reply::Mock(Box::new(mock(id)))
    }

    fn reply(session: &mut Session, in_force: InForce) -> Reply {
        session.choose(Some("orders"), in_force).0
    }

    #[test]
    fn no_mock_real_server_and_a_chosen_mock_are_three_things() {
        let policy = Reply::Unmatched(Unmatched::Error { status: 501 });
        let cases = [
            (Respond::default(), policy.clone(), Source::Unmatched),
            (
                Respond::Real { delay_ms: 0 },
                Reply::Server,
                Source::Endpoint,
            ),
            (fixed("empty", false), mocked("empty"), Source::Endpoint),
            (fixed(REAL, false), Reply::Server, Source::Endpoint),
        ];
        for (respond, expected, source) in cases {
            let chosen = session(respond).choose(Some("orders"), InForce::default());

            assert_eq!(chosen, (expected, source));
        }
        let without = session(Respond::default()).choose(None, InForce::default());
        assert_eq!(without, (policy, Source::Unmatched));
    }

    #[test]
    fn the_summary_says_what_answers_now() {
        let summary = |respond, active| session(respond).summary(active);

        let plain = summary(fixed("empty", false), None);
        assert_eq!((plain.endpoints, plain.mocked), (1, 1));
        assert_eq!(plain.unmatched, Unmatched::Error { status: 501 });
        assert_eq!(plain.scenarios, ["Canceled", "Untouched"]);
        assert_eq!(summary(fixed(REAL, false), None).mocked, 0);
        assert_eq!(summary(Respond::default(), None).mocked, 0);
        // A scenario wins over the endpoint, and brings its own policy.
        assert_eq!(summary(Respond::default(), Some("Canceled")).mocked, 1);
        let untouched = summary(fixed("empty", false), Some("Untouched"));
        assert_eq!(
            (untouched.mocked, untouched.unmatched),
            (0, Unmatched::Drop)
        );
    }

    #[test]
    fn the_device_wins_over_the_project_and_the_project_over_the_endpoint() {
        let mut session = session(fixed("empty", false));
        let active = InForce {
            device: None,
            active: Some("Canceled"),
        };
        let both = InForce {
            device: Some("Untouched"),
            active: Some("Canceled"),
        };

        assert_eq!(reply(&mut session, InForce::default()), mocked("empty"));
        assert_eq!(reply(&mut session, active), mocked("canceled"));
        // Left alone in the scenario of the device: the real server.
        assert_eq!(reply(&mut session, both), Reply::Server);
        assert_eq!(
            session.choose(None, both),
            (
                Reply::Unmatched(Unmatched::Drop),
                Source::DeviceScenario("Untouched".to_owned())
            )
        );
    }

    #[test]
    fn a_mock_for_one_use_is_gone_after_it() {
        let mut session = session(fixed("empty", true));
        let policy = Reply::Unmatched(Unmatched::Error { status: 501 });

        assert_eq!(reply(&mut session, InForce::default()), mocked("empty"));
        assert_eq!(reply(&mut session, InForce::default()), policy);

        // The same project read again does not bring it back; a changed endpoint does.
        let same = session.project().clone();
        session.replace(same);
        assert_eq!(reply(&mut session, InForce::default()), policy);
        let mut changed = session.project().clone();
        changed.endpoints.get_mut("orders").unwrap().path = "/v2/orders".to_owned();
        session.replace(changed);
        assert_eq!(reply(&mut session, InForce::default()), mocked("empty"));
    }

    fn answers(session: &mut Session, count: usize) -> Vec<String> {
        let name = |reply| match reply {
            Reply::Mock(mock) => mock.id,
            other => format!("{other:?}"),
        };
        (0..count)
            .map(|_| name(reply(session, InForce::default())))
            .collect()
    }

    fn sequence(end: SequenceEnd) -> Respond {
        let step = |answer: &str, times| Step {
            answer: answer.to_owned(),
            times,
        };
        Respond::Sequence {
            steps: vec![step("empty", 2), step("canceled", 1)],
            end,
            delay_ms: 0,
        }
    }

    #[test]
    fn a_sequence_stays_on_its_last_step_or_starts_again() {
        let mut stays = session(sequence(SequenceEnd::Stay));
        let mut restarts = session(sequence(SequenceEnd::Restart));

        assert_eq!(
            answers(&mut stays, 5),
            ["empty", "empty", "canceled", "canceled", "canceled"]
        );
        assert_eq!(
            answers(&mut restarts, 5),
            ["empty", "empty", "canceled", "empty", "empty"]
        );
        stays.restart_sequence("orders");
        assert_eq!(answers(&mut stays, 2), ["empty", "empty"]);
    }

    #[test]
    fn a_scenario_does_not_move_a_sequence() {
        let mut session = session(sequence(SequenceEnd::Stay));
        let active = InForce {
            device: None,
            active: Some("Canceled"),
        };

        assert_eq!(answers(&mut session, 1), ["empty"]);
        assert_eq!(reply(&mut session, active), mocked("canceled"));
        assert_eq!(answers(&mut session, 2), ["empty", "canceled"]);
    }

    #[test]
    fn what_the_percentages_leave_goes_to_the_server() {
        let chance = |answer: &str, percent| Chance {
            answer: answer.to_owned(),
            percent,
        };
        let choices = [chance("empty", 30), chance("canceled", 20)];

        for (drawn, expected) in [(0, "empty"), (29, "empty"), (30, "canceled")] {
            assert_eq!(chance_for(&choices, drawn), expected, "{drawn}");
        }
        assert_eq!(chance_for(&choices, 49), "canceled");
        assert_eq!(chance_for(&choices, 50), REAL);
        assert_eq!(chance_for(&choices, 99), REAL);

        let mut always = session(Respond::Random {
            choices: vec![chance("empty", 100)],
            delay_ms: 0,
        });
        assert_eq!(answers(&mut always, 20), ["empty"; 20]);
    }

    #[test]
    fn the_mocks_that_nothing_chose_are_known() {
        let mut session = session(fixed("empty", false));
        let unused = |session: &Session| {
            let mocks = session.unused().map(|(_, _, mock)| mock.id.clone());
            mocks.collect::<Vec<_>>()
        };
        assert_eq!(unused(&session), ["empty", "canceled"]);

        reply(&mut session, InForce::default());

        assert_eq!(unused(&session), ["canceled"]);
    }

    #[test]
    fn calls_are_counted_by_key() {
        let mut session = session(Respond::default());

        assert_eq!((session.count("orders"), session.count("orders")), (1, 2));
        assert_eq!(session.count("GET localhost /other"), 1);
    }
}
