//! [`mockeca_core::next`] as the app sees it.

use mockeca_core::{
    next::{Answer, Next},
    project::{Endpoint, Failure, Mock, MockBody, Respond},
};

use crate::{NameValue, UnmatchedPolicy};

/// Who answers the next call.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum NextAnswer {
    /// There is no choice: the unmatched policy decides.
    Unmatched,
    Real,
    Mock {
        id: String,
    },
    ServerError,
    NoConnection,
    Sequence,
    Random,
    Breakpoint,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MockChoice {
    pub id: String,
    pub name: String,
    /// A mock that is a failure has none.
    pub status: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NextTime {
    /// The endpoint of the project, if there is one.
    pub endpoint: Option<String>,
    pub answer: NextAnswer,
    pub mocks: Vec<MockChoice>,
    pub once: bool,
    pub delay_ms: u64,
    pub unmatched: UnmatchedPolicy,
}

/// [`mockeca_core::project::Failure`] as the app sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FailureKind {
    NoConnection,
    Timeout,
}

/// A mock, to edit.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MockDetails {
    pub id: String,
    pub name: String,
    pub delay_ms: u64,
    pub status: u16,
    pub headers: Vec<NameValue>,
    /// `None` when it has no text: no body, a file or a failure.
    pub body: Option<String>,
    /// The file of the project it sends.
    pub file: Option<String>,
    /// Set when it answers with no response at all.
    pub failure: Option<FailureKind>,
    /// Whether the endpoint uses it a single time.
    pub once: bool,
}

/// A mock of an endpoint, by their ids.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MockRef {
    pub endpoint: String,
    pub mock: String,
}

impl From<Answer> for NextAnswer {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Unmatched => Self::Unmatched,
            Answer::Real => Self::Real,
            Answer::Mock(id) => Self::Mock { id },
            Answer::ServerError => Self::ServerError,
            Answer::NoConnection => Self::NoConnection,
            Answer::Sequence => Self::Sequence,
            Answer::Random => Self::Random,
            Answer::Breakpoint => Self::Breakpoint,
        }
    }
}

impl From<NextAnswer> for Answer {
    fn from(answer: NextAnswer) -> Self {
        match answer {
            NextAnswer::Unmatched => Self::Unmatched,
            NextAnswer::Real => Self::Real,
            NextAnswer::Mock { id } => Self::Mock(id),
            NextAnswer::ServerError => Self::ServerError,
            NextAnswer::NoConnection => Self::NoConnection,
            NextAnswer::Sequence => Self::Sequence,
            NextAnswer::Random => Self::Random,
            NextAnswer::Breakpoint => Self::Breakpoint,
        }
    }
}

impl From<Next> for NextTime {
    fn from(next: Next) -> Self {
        let mocks = next.mocks.into_iter();
        Self {
            endpoint: next.endpoint,
            answer: next.answer.into(),
            mocks: mocks
                .map(|(id, name, status)| MockChoice { id, name, status })
                .collect(),
            once: next.once,
            delay_ms: next.delay_ms,
            unmatched: next.unmatched.into(),
        }
    }
}

impl MockDetails {
    pub fn of(endpoint: &Endpoint, mock: &Mock) -> Self {
        let headers = mock.headers.iter();
        let (body, file) = match &mock.body {
            Some(MockBody::Text { text }) => (Some(text.clone()), None),
            Some(MockBody::File { file }) => (None, Some(file.clone())),
            None => (None, None),
        };
        Self {
            id: mock.id.clone(),
            name: mock.name.clone(),
            delay_ms: mock.delay_ms,
            status: mock.status.unwrap_or(200),
            headers: headers
                .map(|(name, value)| NameValue {
                    name: name.clone(),
                    value: value.clone(),
                })
                .collect(),
            body,
            file,
            failure: mock.failure.map(|failure| match failure {
                Failure::NoConnection => FailureKind::NoConnection,
                Failure::Timeout => FailureKind::Timeout,
            }),
            once: matches!(&endpoint.respond, Respond::Fixed { answer, once: true, .. } if *answer == mock.id),
        }
    }

    /// `mock` with what was edited here. Its failure stays, and its name if it was erased.
    pub fn applied_to(self, mock: &Mock) -> Mock {
        let text = self.body.filter(|text| !text.is_empty());
        let body = match (text, &mock.body) {
            (Some(text), _) => Some(MockBody::Text { text }),
            (None, Some(file @ MockBody::File { .. })) => Some(file.clone()),
            (None, _) => None,
        };
        // A header with no name cannot be sent.
        let headers = self.headers.into_iter();
        let headers = headers.filter(|header| !header.name.trim().is_empty());
        let name = self.name.trim();
        Mock {
            name: if name.is_empty() {
                mock.name.clone()
            } else {
                name.to_owned()
            },
            delay_ms: self.delay_ms,
            status: mock.failure.is_none().then_some(self.status),
            headers: headers.map(|header| (header.name, header.value)).collect(),
            body,
            ..mock.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_edited_goes_back_into_the_mock() {
        let mock = Mock {
            id: "a".to_owned(),
            name: "A".to_owned(),
            status: Some(200),
            delay_ms: 5,
            headers: Vec::new(),
            body: Some(MockBody::File {
                file: "files/a.pdf".to_owned(),
            }),
            failure: None,
        };
        let endpoint: Endpoint = serde_json::from_str(
            r#"{"version":1,"method":"GET","path":"/","respond":{"mode":"fixed","use":"a","once":true}}"#,
        )
        .unwrap();

        let mut details = MockDetails::of(&endpoint, &mock);
        assert!(details.once);
        assert_eq!(details.file.as_deref(), Some("files/a.pdf"));
        details.status = 404;
        details.headers = vec![
            NameValue {
                name: "x-a".to_owned(),
                value: "1".to_owned(),
            },
            NameValue {
                name: " ".to_owned(),
                value: "2".to_owned(),
            },
        ];

        let changed = details.clone().applied_to(&mock);
        assert_eq!(changed.status, Some(404));
        assert_eq!(changed.headers, [("x-a".to_owned(), "1".to_owned())]);
        assert_eq!((changed.body, changed.delay_ms), (mock.body.clone(), 5));
        assert_eq!(changed.name, "A");

        details.name = " Renamed ".to_owned();
        details.delay_ms = 500;
        let changed = details.clone().applied_to(&mock);
        assert_eq!(
            (changed.name, changed.delay_ms),
            ("Renamed".to_owned(), 500)
        );

        details.body = Some("{}".to_owned());
        let text = details.applied_to(&mock).body;
        assert_eq!(
            text,
            Some(MockBody::Text {
                text: "{}".to_owned()
            })
        );
    }

    #[test]
    fn an_answer_goes_and_comes_back() {
        for answer in [
            Answer::Unmatched,
            Answer::Real,
            Answer::Mock("a".to_owned()),
            Answer::ServerError,
            Answer::NoConnection,
            Answer::Sequence,
            Answer::Random,
            Answer::Breakpoint,
        ] {
            assert_eq!(Answer::from(NextAnswer::from(answer.clone())), answer);
        }
    }
}
