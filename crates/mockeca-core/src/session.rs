//! Who answers a request (SPEC section 3, step 4), and what has been counted since the project
//! was opened. No network here: the proxy asks, then does what it is told.

use std::collections::{HashMap, HashSet};

use crate::{
    matching::{Call, Found, Matcher},
    project::{Choice, Endpoint, Mock, Project, REAL, Respond, Scenario, Unmatched},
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

/// The project in use. An empty one lets everything through to the server.
#[derive(Debug, Default)]
pub struct Session {
    project: Project,
    matcher: Matcher,
    /// How many calls each endpoint, or path without one, has had.
    calls: HashMap<String, u32>,
    /// Mocks meant for one use that have had it, as endpoint and mock.
    used: HashSet<(String, String)>,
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
        self.matcher = Matcher::new(&project.endpoints);
        self.project = project;
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn endpoint(&self, id: &str) -> Option<&Endpoint> {
        self.project.endpoints.get(id)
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

    /// The first level that has a choice for this endpoint wins: the scenario of the device,
    /// the active scenario, the endpoint's own mode and then the unmatched policy.
    pub fn choose(&mut self, endpoint: Option<&str>, in_force: InForce) -> (Reply, Source) {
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
            // Sequence and random answers come with their own change.
            Respond::Sequence { .. } | Respond::Random { .. } => Some(Reply::Server),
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

    #[test]
    fn calls_are_counted_by_key() {
        let mut session = session(Respond::default());

        assert_eq!((session.count("orders"), session.count("orders")), (1, 2));
        assert_eq!(session.count("GET localhost /other"), 1);
    }
}
