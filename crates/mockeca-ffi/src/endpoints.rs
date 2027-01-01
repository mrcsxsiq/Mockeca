//! The saved endpoints of the open project, as the app lists and edits them.

use std::path::Path;

use mockeca_core::{
    edit::Content,
    project::{Chance, Endpoint, Failure, Match, Respond, SequenceEnd, Step, Stops},
};

use crate::{Engine, EngineError, MockChoice, MockRef, NameValue, NextAnswer, failed, lock};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SequenceStep {
    /// The id of a response, or `real`.
    pub answer: String,
    pub times: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Share {
    /// The id of a response, or `real`.
    pub answer: String,
    pub percent: u8,
}

/// How an endpoint picks its answer.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RespondMode {
    Fixed,
    Sequence {
        steps: Vec<SequenceStep>,
        /// Whether it starts over after the last step, instead of staying on it.
        restarts: bool,
    },
    Random {
        shares: Vec<Share>,
    },
}

/// What a response is to be made of.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum NewContent {
    Json,
    /// The file at `source`, which is copied into the project.
    File {
        source: String,
        content_type: String,
    },
    NoConnection,
    Timeout,
}

impl From<&Respond> for RespondMode {
    fn from(respond: &Respond) -> Self {
        match respond {
            Respond::Sequence { steps, end, .. } => Self::Sequence {
                steps: steps
                    .iter()
                    .map(|step| SequenceStep {
                        answer: step.answer.clone(),
                        times: step.times,
                    })
                    .collect(),
                restarts: *end == SequenceEnd::Restart,
            },
            Respond::Random { choices, .. } => Self::Random {
                shares: choices
                    .iter()
                    .map(|chance| Share {
                        answer: chance.answer.clone(),
                        percent: chance.percent,
                    })
                    .collect(),
            },
            Respond::None { .. } | Respond::Real { .. } | Respond::Fixed { .. } => Self::Fixed,
        }
    }
}

/// What a request must have, besides the method and the path.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MatchBy {
    Path,
    Query { params: Vec<NameValue> },
    Body { field: String, value: String },
    Graphql { operation: String },
}

/// Which calls an endpoint is for, and where it stops them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EndpointRequest {
    pub method: String,
    pub path: String,
    pub matching: MatchBy,
    pub stops_request: bool,
    pub stops_response: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EndpointInfo {
    pub id: String,
    /// Without one, the endpoint is the same on every host of the project.
    pub host: Option<String>,
    pub request: EndpointRequest,
    /// Who answers when no scenario says otherwise.
    pub answer: NextAnswer,
    pub mode: RespondMode,
    pub mocks: Vec<MockChoice>,
}

impl From<&Match> for MatchBy {
    fn from(matching: &Match) -> Self {
        match matching {
            Match::Path => Self::Path,
            Match::Query { params } => Self::Query {
                params: params
                    .iter()
                    .map(|(name, value)| NameValue {
                        name: name.clone(),
                        value: value.clone(),
                    })
                    .collect(),
            },
            Match::Body { field, value } => Self::Body {
                field: field.clone(),
                value: value.clone(),
            },
            Match::Graphql { operation } => Self::Graphql {
                operation: operation.clone(),
            },
        }
    }
}

impl From<MatchBy> for Match {
    fn from(matching: MatchBy) -> Self {
        match matching {
            MatchBy::Path => Self::Path,
            MatchBy::Query { params } => Self::Query {
                params: params
                    .into_iter()
                    .filter(|param| !param.name.is_empty())
                    .map(|param| (param.name, param.value))
                    .collect(),
            },
            MatchBy::Body { field, value } => Self::Body { field, value },
            MatchBy::Graphql { operation } => Self::Graphql { operation },
        }
    }
}

impl EndpointInfo {
    fn of(id: String, endpoint: &Endpoint) -> Self {
        Self {
            id,
            host: endpoint.host.clone(),
            request: EndpointRequest {
                method: endpoint.method.clone(),
                path: endpoint.path.clone(),
                matching: (&endpoint.matching).into(),
                stops_request: endpoint.breakpoint.request,
                stops_response: endpoint.breakpoint.response,
            },
            answer: endpoint.own_answer().into(),
            mode: (&endpoint.respond).into(),
            mocks: endpoint
                .mocks
                .iter()
                .map(|mock| MockChoice {
                    id: mock.id.clone(),
                    name: mock.name.clone(),
                    status: mock.failure.is_none().then(|| mock.status.unwrap_or(200)),
                })
                .collect(),
        }
    }
}

#[uniffi::export]
impl Engine {
    /// The endpoints of the open project, in its order.
    pub fn endpoints(&self) -> Vec<EndpointInfo> {
        let proxy = lock(&self.proxy);
        let endpoints = proxy.as_ref().map(|proxy| proxy.endpoints());
        endpoints
            .unwrap_or_default()
            .into_iter()
            .map(|(id, endpoint)| EndpointInfo::of(id, &endpoint))
            .collect()
    }

    /// Writes which calls an endpoint is for, and where it stops them.
    pub fn change_endpoint(&self, id: &str, request: EndpointRequest) -> Result<(), EngineError> {
        self.edit(|project| {
            let stops = Stops {
                request: request.stops_request,
                response: request.stops_response,
            };
            project.set_request(
                id,
                &request.method,
                &request.path,
                request.matching.into(),
                stops,
            )
        })
    }

    /// Chooses who answers the calls to an endpoint.
    pub fn answer_endpoint(&self, id: &str, answer: NextAnswer) -> Result<(), EngineError> {
        self.edit(|project| project.set_answer(id, &answer.into()))
    }

    /// Makes an endpoint answer one step after the other.
    pub fn set_sequence(
        &self,
        id: &str,
        steps: Vec<SequenceStep>,
        restarts: bool,
    ) -> Result<(), EngineError> {
        let steps: Vec<Step> = steps
            .into_iter()
            .map(|step| Step {
                answer: step.answer,
                times: step.times,
            })
            .collect();
        let end = if restarts {
            SequenceEnd::Restart
        } else {
            SequenceEnd::Stay
        };
        self.edit(|project| project.set_sequence(id, steps, end))
    }

    /// Makes an endpoint answer at random. The shares add up to 100 at most.
    pub fn set_random(&self, id: &str, shares: Vec<Share>) -> Result<(), EngineError> {
        let choices: Vec<Chance> = shares
            .into_iter()
            .map(|share| Chance {
                answer: share.answer,
                percent: share.percent,
            })
            .collect();
        self.edit(|project| project.set_random(id, choices))
    }

    /// The next call to an endpoint with a sequence is its first step again.
    pub fn restart_sequence(&self, id: &str) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.restart_sequence(id);
        }
    }

    /// Changes what a response is made of.
    pub fn set_content(&self, mock: MockRef, content: NewContent) -> Result<(), EngineError> {
        let content = match content {
            NewContent::Json => Content::Json,
            NewContent::NoConnection => Content::Failure(Failure::NoConnection),
            NewContent::Timeout => Content::Failure(Failure::Timeout),
            NewContent::File {
                source,
                content_type,
            } => {
                let proxy = lock(&self.proxy);
                let proxy = proxy
                    .as_ref()
                    .ok_or_else(|| failed("the proxy is not running"))?;
                Content::File {
                    file: proxy.add_file(Path::new(&source)).map_err(failed)?,
                    content_type,
                }
            }
        };
        self.edit(|project| project.set_content(&mock.endpoint, &mock.mock, content))
    }

    pub fn remove_endpoint(&self, id: &str) -> Result<(), EngineError> {
        self.edit(|project| project.remove_endpoint(id))
    }

    /// Adds an empty response to an endpoint. What answers stays.
    pub fn new_mock(&self, endpoint: &str, name: &str) -> Result<MockRef, EngineError> {
        self.edit(|project| {
            Ok(MockRef {
                mock: project.new_mock(endpoint, name)?,
                endpoint: endpoint.to_owned(),
            })
        })
    }

    pub fn remove_mock(&self, mock: MockRef) -> Result<(), EngineError> {
        self.edit(|project| project.remove_mock(&mock.endpoint, &mock.mock))
    }
}
