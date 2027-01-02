//! Who answers the next call like one that was captured, and how that is changed from it
//! (SPEC section 7: "Next time" and "Mock this response").

use hudsucker::hyper::Uri;

use crate::{
    capture::{Record, Text},
    hosts::{HostAction, HostPolicy},
    mask::Mask,
    matching::{Call, Matcher},
    project::{
        Choice, Endpoint, Failure, Host, Match, Mock, MockBody, Project, Respond, Scenario, Stops,
        Unmatched, VERSION,
    },
};

const SERVER_ERROR: &str = r#"{"error":"server_error","message":"Simulated server error."}"#;

/// Who answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// There is no choice: the unmatched policy decides.
    Unmatched,
    Real,
    Mock(String),
    /// A 500, kept as a mock of the endpoint once it is chosen.
    ServerError,
    /// The connection is dropped.
    NoConnection,
    /// A sequence of mocks.
    Sequence,
    Random,
    /// A scenario stops the request and asks.
    Breakpoint,
}

/// What a captured request says about its next call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Next {
    /// The endpoint of the project that answers it, if there is one.
    pub endpoint: Option<String>,
    pub answer: Answer,
    /// Its mocks, as id, name and status; one that is a failure has none.
    pub mocks: Vec<(String, String, Option<u16>)>,
    /// Whether the chosen mock is for one use.
    pub once: bool,
    pub delay_ms: u64,
    pub unmatched: Unmatched,
}

/// A mock that cannot be made out of an exchange.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Unusable {
    #[error("there is no response to copy")]
    NoResponse,
    #[error("the response is not text")]
    NotText,
    #[error("the address of the request cannot be read")]
    Address,
    #[error("the project no longer has it")]
    Gone,
    #[error("the response is a mock, and not what the server sent")]
    NotFromServer,
    #[error("there is already an endpoint for this method and path")]
    Exists,
    #[error("the scenario `{0}` uses this rule")]
    InScenario(String),
    #[error("there is already a scenario named `{0}`")]
    Named(String),
    #[error("a scenario needs a name")]
    NoName,
}

struct Asked {
    method: String,
    host: String,
    path: String,
    query: String,
    body: String,
}

impl Asked {
    fn of(record: &Record) -> Result<Self, Unusable> {
        let uri: Uri = record.url.parse().map_err(|_| Unusable::Address)?;
        let body = match record.request.text() {
            Text::Text(text) => text,
            _ => String::new(),
        };
        Ok(Self {
            method: record.method.to_string(),
            host: uri.host().ok_or(Unusable::Address)?.to_owned(),
            path: uri.path().to_owned(),
            query: uri.query().unwrap_or_default().to_owned(),
            body,
        })
    }

    fn endpoint(&self, project: &Project) -> Option<String> {
        let found = Matcher::new(&project.endpoints).find(&Call {
            method: &self.method,
            host: &self.host,
            path: &self.path,
            query: &self.query,
            body: &self.body,
        });
        found.map(|found| found.id)
    }

    /// The operation of a GraphQL request, which is an endpoint of its own.
    fn operation(&self) -> Option<String> {
        if self.method != "POST" || !self.path.ends_with("/graphql") {
            return None;
        }
        let body: serde_json::Value = serde_json::from_str(&self.body).ok()?;
        body.get("operationName")?.as_str().map(str::to_owned)
    }
}

impl Project {
    /// What answers the next call like `record`, with `scenario` on.
    pub fn next(&self, record: &Record, scenario: Option<&str>) -> Result<Next, Unusable> {
        let id = Asked::of(record)?.endpoint(self);
        let endpoint = id.as_deref().and_then(|id| self.endpoints.get(id));
        let scenario: Option<&Scenario> =
            scenario.and_then(|name| self.scenarios.iter().find(|known| known.name == name));
        let answer = match scenario {
            Some(scenario) => in_scenario(scenario, id.as_deref()),
            None => endpoint.map_or(Answer::Unmatched, own_answer),
        };
        let mocks = endpoint.map_or_else(Vec::new, |endpoint| {
            let mocks = endpoint.mocks.iter();
            mocks
                .map(|mock| {
                    let status = mock.failure.is_none().then(|| mock.status.unwrap_or(200));
                    (mock.id.clone(), mock.name.clone(), status)
                })
                .collect()
        });
        let once = scenario.is_none()
            && endpoint.is_some_and(|endpoint| {
                matches!(endpoint.respond, Respond::Fixed { once: true, .. })
            });
        Ok(Next {
            once,
            delay_ms: endpoint.map_or(0, |endpoint| endpoint.respond.delay_ms()),
            unmatched: scenario.map_or_else(
                || self.settings.unmatched.clone(),
                |scenario| scenario.unmatched.clone(),
            ),
            endpoint: id,
            answer,
            mocks,
        })
    }

    /// The id of the endpoint of `record`, which is added when the project has none.
    pub fn endpoint_for(&mut self, record: &Record) -> Result<String, Unusable> {
        let asked = Asked::of(record)?;
        if let Some(id) = asked.endpoint(self) {
            return Ok(id);
        }
        let operation = asked.operation();
        let words = match &operation {
            Some(operation) => format!("{}/{operation}", asked.path),
            None => asked.path.clone(),
        };
        let id = self.new_endpoint_id(&asked.method, &words);
        let endpoint = Endpoint {
            version: VERSION,
            method: asked.method,
            host: Some(asked.host),
            path: asked.path,
            matching: operation.map_or(Match::Path, |operation| Match::Graphql { operation }),
            respond: Respond::default(),
            breakpoint: Stops::default(),
            mocks: Vec::new(),
        };
        self.read_host(endpoint.host.as_deref());
        self.endpoints.insert(id.clone(), endpoint);
        Ok(id)
    }

    /// Reads `hosts` in this project. Blank ones, and those it already says something about,
    /// are left as they are.
    pub fn read_hosts(&mut self, hosts: &[String]) {
        for host in hosts {
            let host = host.trim();
            self.read_host((!host.is_empty()).then_some(host));
        }
    }

    /// A project that mocks a host reads it, also where no one chose it, as in `mockeca run`.
    /// What the project already says about the host stays.
    pub(crate) fn read_host(&mut self, host: Option<&str>) {
        let Some(host) = host else { return };
        let mut listed = HostPolicy::nothing();
        for entry in &self.settings.hosts {
            listed.set(&entry.pattern, entry.action);
        }
        if listed.is_listed(host) {
            return;
        }
        self.settings.hosts.push(Host {
            pattern: host.to_owned(),
            action: HostAction::Read,
        });
    }

    /// Makes `answer` the choice of the endpoint of `record`. Its delay stays.
    pub fn choose(&mut self, record: &Record, answer: &Answer) -> Result<(), Unusable> {
        let id = self.endpoint_for(record)?;
        self.set_answer(&id, answer)
    }

    /// The delay of the endpoint of `record`, which also applies to the server.
    pub fn delay(&mut self, record: &Record, delay_ms: u64) -> Result<(), Unusable> {
        let id = self.endpoint_for(record)?;
        let endpoint = self.endpoints.get_mut(&id).ok_or(Unusable::Gone)?;
        *endpoint.respond.delay_ms_mut() = delay_ms;
        Ok(())
    }

    /// Copies the response of `record` into a mock of its endpoint, with its secrets hidden,
    /// and returns the ids of both. `of_server` takes what the server sent, when the app got
    /// something else.
    pub fn mock_of(
        &mut self,
        record: &Record,
        name: &str,
        of_server: bool,
    ) -> Result<(String, String), Unusable> {
        let answer = record.server.as_ref().filter(|_| of_server);
        let answer = answer.or(record.response.as_ref());
        let answer = answer.ok_or(Unusable::NoResponse)?;
        let body = match answer.message.text() {
            Text::Text(text) => text,
            Text::Empty => String::new(),
            Text::Binary | Text::NotKept => return Err(Unusable::NotText),
        };
        let mask = Mask::with(&self.settings.mask);

        let mut headers = answer.message.header_list();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("x-mockeca"));
        let mut mock = mask.mock("", name, answer.status, &headers, &body);
        if body.is_empty() {
            mock.body = None;
        }
        self.add_mock(record, mock)
    }

    /// Adds `mock` to the endpoint of `record`, under an id made of its name, and returns the
    /// ids of both. What answers next stays. A mock typed by hand is kept as typed.
    pub fn add_mock(&mut self, record: &Record, mock: Mock) -> Result<(String, String), Unusable> {
        let id = self.endpoint_for(record)?;
        let endpoint = self.endpoints.get_mut(&id).ok_or(Unusable::Gone)?;
        let mock_id = free_id(endpoint, &mock.name);
        endpoint.mocks.push(Mock {
            id: mock_id.clone(),
            ..mock
        });
        Ok((id, mock_id))
    }

    /// Puts `changed` in place of the mock of the same id.
    pub fn change_mock(&mut self, endpoint: &str, changed: Mock) -> Result<(), Unusable> {
        let endpoint = self.endpoints.get_mut(endpoint).ok_or(Unusable::Gone)?;
        let mut mocks = endpoint.mocks.iter_mut();
        let mock = mocks.find(|mock| mock.id == changed.id);
        *mock.ok_or(Unusable::Gone)? = changed;
        Ok(())
    }

    /// Whether the chosen mock of an endpoint is for one use.
    pub fn set_once(&mut self, endpoint: &str, mock: &str, once: bool) -> Result<(), Unusable> {
        let endpoint = self.endpoints.get_mut(endpoint).ok_or(Unusable::Gone)?;
        if let Respond::Fixed {
            answer, once: kept, ..
        } = &mut endpoint.respond
            && answer == mock
        {
            *kept = once;
        }
        Ok(())
    }
}

impl Endpoint {
    /// Who answers when no scenario says otherwise.
    pub fn own_answer(&self) -> Answer {
        own_answer(self)
    }

    /// Makes `answer` the choice of this endpoint. Its delay stays. A sequence, a random
    /// answer and a stop are set up elsewhere, and change nothing here.
    pub(crate) fn answer_with(&mut self, answer: &Answer) -> Result<(), Unusable> {
        let delay_ms = self.respond.delay_ms();
        let fixed = |answer| Respond::Fixed {
            answer,
            once: false,
            delay_ms,
        };
        self.respond = match answer {
            Answer::Unmatched => Respond::None { delay_ms },
            Answer::Real => Respond::Real { delay_ms },
            Answer::Mock(mock) => {
                self.mock(mock).ok_or(Unusable::Gone)?;
                fixed(mock.clone())
            }
            Answer::ServerError => fixed(preset(self, server_error())),
            Answer::NoConnection => fixed(preset(self, no_connection())),
            Answer::Sequence | Answer::Random | Answer::Breakpoint => return Ok(()),
        };
        Ok(())
    }
}

fn own_answer(endpoint: &Endpoint) -> Answer {
    match &endpoint.respond {
        Respond::None { .. } => Answer::Unmatched,
        Respond::Real { .. } => Answer::Real,
        Respond::Fixed { answer, .. } => of_use(answer),
        Respond::Sequence { .. } => Answer::Sequence,
        Respond::Random { .. } => Answer::Random,
    }
}

fn of_use(answer: &str) -> Answer {
    if answer == crate::project::REAL {
        Answer::Real
    } else {
        Answer::Mock(answer.to_owned())
    }
}

/// In a scenario, an endpoint left alone means the real server.
fn in_scenario(scenario: &Scenario, endpoint: Option<&str>) -> Answer {
    let Some(id) = endpoint else {
        return Answer::Unmatched;
    };
    match scenario.choices.get(id) {
        None | Some(Choice::Real) => Answer::Real,
        Some(Choice::Mock(mock)) => of_use(mock),
        Some(Choice::ServerError) => Answer::ServerError,
        Some(Choice::NoConnection) => Answer::NoConnection,
        Some(Choice::Breakpoint) => Answer::Breakpoint,
    }
}

/// The mock of the endpoint that does what `wanted` does, added when there is none.
fn preset(endpoint: &mut Endpoint, wanted: Mock) -> String {
    let same = |mock: &&Mock| {
        mock.status == wanted.status && mock.body == wanted.body && mock.failure == wanted.failure
    };
    if let Some(mock) = endpoint.mocks.iter().find(same) {
        return mock.id.clone();
    }
    let id = free_id(endpoint, &wanted.name);
    endpoint.mocks.push(Mock {
        id: id.clone(),
        ..wanted
    });
    id
}

/// The ready-made answer of a server that broke. It is no mock of the project: it has no id.
pub fn server_error() -> Mock {
    let json = "application/json; charset=utf-8".to_owned();
    Mock {
        id: String::new(),
        name: "Server error".to_owned(),
        status: Some(500),
        delay_ms: 0,
        headers: vec![("content-type".to_owned(), json)],
        body: Some(MockBody::Text {
            text: SERVER_ERROR.to_owned(),
        }),
        failure: None,
    }
}

/// The ready-made answer that drops the connection.
pub fn no_connection() -> Mock {
    Mock {
        id: String::new(),
        name: "Drop connection".to_owned(),
        status: None,
        delay_ms: 0,
        headers: Vec::new(),
        body: None,
        failure: Some(Failure::NoConnection),
    }
}

/// An id made of the words of `name` that no mock of the endpoint has.
pub(crate) fn free_id(endpoint: &Endpoint, name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let base = if words.is_empty() {
        "mock".to_owned()
    } else {
        words.join("-")
    };
    let mut id = base.clone();
    let mut number = 2;
    while id == crate::project::REAL || endpoint.mock(&id).is_some() {
        id = format!("{base}-{number}");
        number += 1;
    }
    id
}
