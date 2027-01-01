//! What the popup of a held request decides, as the app says it.

use mockeca_core::{
    next,
    project::{Mock, MockBody},
    proxy::Changes,
};

use crate::{MockDetails, MockRef, NameValue};

/// What was changed of a held request. What is `None` goes as it came.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct RequestChanges {
    pub method: Option<String>,
    /// The path and the query.
    pub target: Option<String>,
    pub headers: Option<Vec<NameValue>>,
    pub body: Option<String>,
    /// Whether to stop again with the answer ready. `None` leaves what the breakpoints say.
    pub stop_response: Option<bool>,
}

/// What was changed of a held answer. What is `None` goes as it came.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct ResponseChanges {
    pub status: Option<u16>,
    pub headers: Option<Vec<NameValue>>,
    pub body: Option<String>,
}

/// A response picked at the popup.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum HeldAnswer {
    /// A mock of the project, as it is or with what was edited for this time.
    Mock {
        mock: MockRef,
        edited: Option<MockDetails>,
    },
    ServerError,
    NoConnection,
    /// What was typed, which is no mock of the project.
    Typed {
        status: u16,
        headers: Vec<NameValue>,
        body: String,
    },
}

impl From<ResponseChanges> for Changes {
    fn from(changes: ResponseChanges) -> Self {
        Self {
            status: changes.status,
            headers: changes.headers.map(pairs),
            body: changes.body,
            ..Self::default()
        }
    }
}

impl From<RequestChanges> for Changes {
    fn from(changes: RequestChanges) -> Self {
        Self {
            status: None,
            method: changes.method,
            target: changes.target,
            headers: changes.headers.map(pairs),
            body: changes.body,
            stop_response: changes.stop_response,
        }
    }
}

impl HeldAnswer {
    /// The mock that answers. `saved` finds one of the project. `None` when it is gone.
    pub fn mock(self, saved: impl FnOnce(&MockRef) -> Option<Mock>) -> Option<Mock> {
        Some(match self {
            Self::Mock { mock, edited } => {
                let mock = saved(&mock)?;
                match edited {
                    Some(edited) => edited.applied_to(&mock),
                    None => mock,
                }
            }
            Self::ServerError => next::server_error(),
            Self::NoConnection => next::no_connection(),
            Self::Typed {
                status,
                headers,
                body,
            } => typed(String::new(), status, headers, body),
        })
    }
}

/// The ready-made server error, to show and edit before it is returned.
#[uniffi::export]
pub fn server_error_response() -> MockDetails {
    let mock = next::server_error();
    let body = match mock.body {
        Some(MockBody::Text { text }) => Some(text),
        _ => None,
    };
    let headers = mock.headers.into_iter();
    MockDetails {
        id: mock.id,
        name: mock.name,
        delay_ms: mock.delay_ms,
        status: mock.status.unwrap_or(500),
        headers: headers
            .map(|(name, value)| NameValue { name, value })
            .collect(),
        body,
        file: None,
        failure: false,
        once: false,
    }
}

/// A mock made of what was typed.
pub fn typed(name: String, status: u16, headers: Vec<NameValue>, body: String) -> Mock {
    let mut headers = pairs(headers);
    // A header with no name cannot be sent, and those that frame a body are not typed: a
    // response that was captured brings its own.
    let framing = [
        "content-length",
        "content-encoding",
        "transfer-encoding",
        "connection",
        "x-mockeca",
    ];
    headers.retain(|(name, _)| {
        let name = name.trim();
        !name.is_empty() && !framing.iter().any(|own| name.eq_ignore_ascii_case(own))
    });
    Mock {
        id: String::new(),
        name,
        status: Some(status),
        delay_ms: 0,
        headers,
        body: (!body.is_empty()).then_some(MockBody::Text { text: body }),
        failure: None,
    }
}

fn pairs(headers: Vec<NameValue>) -> Vec<(String, String)> {
    let headers = headers.into_iter();
    headers.map(|header| (header.name, header.value)).collect()
}
