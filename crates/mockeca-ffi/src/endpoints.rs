//! The saved endpoints of the open project, as the app lists and edits them.

use mockeca_core::project::{Endpoint, Match, Stops};

use crate::{Engine, EngineError, MockChoice, MockRef, NameValue, NextAnswer, lock};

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
