//! [`mockeca_core::capture::Record`] as the app sees it.

use mockeca_core::capture::{self, Record, Text};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NameValue {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum BodyText {
    Empty,
    Text {
        text: String,
    },
    /// Not text, or compressed in a way that cannot be read.
    Binary,
    /// Too large to keep, or let go to make room.
    NotKept,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MessageDetails {
    pub headers: Vec<NameValue>,
    pub body: BodyText,
    /// Bytes of the body, as they went.
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AnswerDetails {
    pub status: u16,
    pub message: MessageDetails,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PhaseKind {
    /// Waiting at a breakpoint.
    Held,
    Dns,
    Connect,
    Tls,
    Send,
    Wait,
    Mockeca,
    Delay,
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PhaseDetails {
    pub kind: PhaseKind,
    pub micros: u64,
}

/// What the inspector shows of one exchange.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ExchangeDetails {
    pub request: MessageDetails,
    pub query: Vec<NameValue>,
    /// What the app received.
    pub response: Option<AnswerDetails>,
    /// What the server sent, when the app received something else.
    pub server: Option<AnswerDetails>,
    /// The answer that waits at the popup.
    pub held: Option<AnswerDetails>,
    pub protocol: Option<String>,
    pub server_ip: Option<String>,
    pub phases: Vec<PhaseDetails>,
    /// With its secrets hidden.
    pub curl: String,
}

impl ExchangeDetails {
    pub fn of(record: &Record, curl: String) -> Self {
        Self {
            request: message(&record.request),
            query: pairs(record.query()),
            response: record.response.as_ref().map(answer),
            server: record.server.as_ref().map(answer),
            held: record.held.as_ref().map(answer),
            protocol: record.protocol.clone(),
            server_ip: record.server_ip.map(|ip| ip.to_string()),
            phases: record.phases().into_iter().map(phase).collect(),
            curl,
        }
    }
}

fn pairs(pairs: Vec<(String, String)>) -> Vec<NameValue> {
    let pairs = pairs.into_iter();
    pairs
        .map(|(name, value)| NameValue { name, value })
        .collect()
}

fn message(message: &capture::Message) -> MessageDetails {
    MessageDetails {
        headers: pairs(message.header_list()),
        body: match message.text() {
            Text::Empty => BodyText::Empty,
            Text::Text(text) => BodyText::Text { text },
            Text::Binary => BodyText::Binary,
            Text::NotKept => BodyText::NotKept,
        },
        size: message.body.size,
    }
}

fn answer(answer: &capture::Answer) -> AnswerDetails {
    AnswerDetails {
        status: answer.status,
        message: message(&answer.message),
    }
}

fn phase(phase: capture::Phase) -> PhaseDetails {
    use capture::PhaseKind as Core;
    let kind = match phase.kind {
        Core::Held => PhaseKind::Held,
        Core::Dns => PhaseKind::Dns,
        Core::Connect => PhaseKind::Connect,
        Core::Tls => PhaseKind::Tls,
        Core::Send => PhaseKind::Send,
        Core::Wait => PhaseKind::Wait,
        Core::Mockeca => PhaseKind::Mockeca,
        Core::Delay => PhaseKind::Delay,
        Core::Download => PhaseKind::Download,
    };
    PhaseDetails {
        kind,
        micros: u64::try_from(phase.length.as_micros()).unwrap_or(u64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use hudsucker::hyper::{
        HeaderMap, Method,
        body::Bytes,
        header::{AUTHORIZATION, HeaderValue},
    };

    use super::*;

    #[test]
    fn a_record_is_handed_over_as_it_is() {
        let started = Instant::now();
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer abc"));
        let url = "https://api.example.com/a?page=2".to_owned();
        let mut record = Record::new(Method::POST, url, headers, started);
        record.request.body = capture::Kept::whole(Bytes::from_static(b"{}"));
        record.response = Some(capture::Answer {
            status: 201,
            message: capture::Message {
                headers: HeaderMap::new(),
                body: capture::Kept::whole(Bytes::from_static(&[0xff])),
            },
        });
        record.server_ip = Some([203, 0, 113, 20].into());
        record.marks.delivered = Some(started + Duration::from_millis(3));

        let details = ExchangeDetails::of(&record, "curl".to_owned());

        let pair = |name: &str, value: &str| NameValue {
            name: name.to_owned(),
            value: value.to_owned(),
        };
        assert_eq!(
            details.request.headers,
            [pair("authorization", "Bearer abc")]
        );
        assert_eq!(
            details.request.body,
            BodyText::Text {
                text: "{}".to_owned()
            }
        );
        assert_eq!(details.query, [pair("page", "2")]);
        let response = details.response.unwrap();
        assert_eq!((response.status, response.message.size), (201, 1));
        assert_eq!(response.message.body, BodyText::Binary);
        assert_eq!(details.server, None);
        assert_eq!(details.server_ip.as_deref(), Some("203.0.113.20"));
        let phases = [PhaseDetails {
            kind: PhaseKind::Mockeca,
            micros: 3000,
        }];
        assert_eq!(details.phases, phases);
    }
}
