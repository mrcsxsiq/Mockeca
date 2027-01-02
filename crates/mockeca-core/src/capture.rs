//! What was said in each exchange, kept in memory for the inspector (SPEC section 7). None of it
//! is written to disk, and what leaves it as text to be copied is masked.

use std::{
    collections::{BTreeMap, VecDeque},
    fmt::Write as _,
    net::IpAddr,
    time::{Duration, Instant, SystemTime},
};

use hudsucker::hyper::{
    HeaderMap, Method,
    body::Bytes,
    header::{ACCEPT_ENCODING, CONNECTION, CONTENT_LENGTH, HOST},
};
use percent_encoding::percent_decode_str;

use crate::{encoding, mask::Mask};

/// The most of one body that is kept.
pub const BODY_LIMIT: usize = 10 * 1024 * 1024;
/// The most that all the bodies take together: the oldest go first.
const TOTAL_LIMIT: usize = 256 * 1024 * 1024;
/// The most exchanges that are remembered, unless the user chooses another number.
const COUNT_LIMIT: usize = 10_000;
/// The most messages of one connection that are kept: the oldest go first.
pub const MESSAGE_LIMIT: usize = 1_000;

/// Which way a message went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    ToServer,
    ToApp,
}

/// What kind of connection stays open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveKind {
    WebSocket,
    /// Server-sent events, which only go to the app.
    Events,
}

/// One message of a connection that stays open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveMessage {
    /// From 1, in the order the messages went through.
    pub seq: u64,
    pub direction: Direction,
    pub at: SystemTime,
    /// False for a binary message.
    pub text: bool,
    /// Empty when the message is not kept.
    pub data: Bytes,
    pub size: u64,
    /// The app has not received it yet.
    pub held: bool,
    /// The user made it up: neither side sent it.
    pub simulated: bool,
}

/// The messages of one connection.
#[derive(Debug, Clone, Default)]
pub struct Messages {
    kept: VecDeque<LiveMessage>,
    said: u64,
}

impl Messages {
    /// Keeps a message, giving it the next number, which it returns.
    pub fn push(&mut self, mut message: LiveMessage) -> u64 {
        self.said += 1;
        message.seq = self.said;
        if message.data.len() > BODY_LIMIT {
            message.data = Bytes::new();
        }
        self.kept.push_back(message);
        if self.kept.len() > MESSAGE_LIMIT {
            self.kept.pop_front();
        }
        self.said
    }

    pub fn get(&self, seq: u64) -> Option<&LiveMessage> {
        self.kept.get(self.place(seq)?)
    }

    /// Notes that a held message went on, with `data` in its place when given, and returns
    /// what went and whether it is text.
    pub fn release(&mut self, seq: u64, data: Option<Bytes>) -> Option<(Bytes, bool)> {
        let place = self.place(seq)?;
        let message = self.kept.get_mut(place)?;
        message.held = false;
        if let Some(data) = data {
            message.size = data.len() as u64;
            message.data = data;
        }
        Some((message.data.clone(), message.text))
    }

    fn place(&self, seq: u64) -> Option<usize> {
        let first = self.kept.front()?.seq;
        usize::try_from(seq.checked_sub(first)?).ok()
    }

    fn weight(&self) -> usize {
        self.kept.iter().map(|message| message.data.len()).sum()
    }
}

/// A body as it went through.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    /// Empty when the body is not kept.
    pub bytes: Bytes,
    /// All the bytes that went through.
    pub size: u64,
}

impl Kept {
    pub fn whole(bytes: Bytes) -> Self {
        let size = bytes.len() as u64;
        if bytes.len() > BODY_LIMIT {
            Self {
                bytes: Bytes::new(),
                size,
            }
        } else {
            Self { bytes, size }
        }
    }
}

/// Headers and body of a request or of an answer.
#[derive(Debug, Clone, Default)]
pub struct Message {
    pub headers: HeaderMap,
    pub body: Kept,
}

/// What a body says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    Empty,
    Text(String),
    /// Not text, or compressed in a way that cannot be read.
    Binary,
    /// Too large to keep, or let go to make room.
    NotKept,
}

impl Message {
    pub fn text(&self) -> Text {
        if self.body.size == 0 {
            return Text::Empty;
        }
        if self.body.bytes.is_empty() {
            return Text::NotKept;
        }
        encoding::decoded(&self.headers, &self.body.bytes)
            .and_then(|plain| String::from_utf8(plain.into_owned()).ok())
            .map_or(Text::Binary, Text::Text)
    }

    /// The headers as name and value, in the order they are held.
    pub fn header_list(&self) -> Vec<(String, String)> {
        self.headers
            .iter()
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                (name.as_str().to_owned(), value)
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct Answer {
    pub status: u16,
    pub message: Message,
}

/// How the connection to the server was made.
#[derive(Debug, Clone, Copy)]
pub struct Opened {
    pub dns: Duration,
    pub tcp: Duration,
    /// `None` without TLS.
    pub tls: Option<Duration>,
    /// When it was ready. One that is older than the request was reused by it.
    pub at: Instant,
}

/// The moments of an exchange.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    pub started: Option<Instant>,
    /// When it left for the server.
    pub forwarded: Option<Instant>,
    /// When the whole of it had left.
    pub sent: Option<Instant>,
    /// When the server started to answer.
    pub responded: Option<Instant>,
    /// When the app started to get the answer.
    pub delivered: Option<Instant>,
    /// When the app had all of it.
    pub ended: Option<Instant>,
    /// Waiting at breakpoints.
    pub held: Duration,
    /// The delay of the endpoint, mock or rule.
    pub delay: Duration,
    pub connection: Option<Opened>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseKind {
    Held,
    Dns,
    Connect,
    Tls,
    Send,
    Wait,
    /// The time Mockeca took to answer in place of the server.
    Mockeca,
    Delay,
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Phase {
    pub kind: PhaseKind,
    pub length: Duration,
}

/// One exchange.
#[derive(Debug, Clone)]
pub struct Record {
    pub method: Method,
    /// The whole address.
    pub url: String,
    pub request: Message,
    /// What the app received. `None` until there is an answer, and when there is none.
    pub response: Option<Answer>,
    /// What the server sent, when the app received something else.
    pub server: Option<Answer>,
    /// The answer that waits at the popup, while it does.
    pub held: Option<Answer>,
    /// Of the connection to the server, such as `HTTP/2, TLS 1.3`.
    pub protocol: Option<String>,
    pub server_ip: Option<IpAddr>,
    pub marks: Marks,
    /// Which call of its endpoint it was, from 1. 0 when it was not counted.
    pub call: u32,
    /// Of a WebSocket or a stream of events.
    pub messages: Messages,
}

impl Record {
    pub fn new(method: Method, url: String, headers: HeaderMap, started: Instant) -> Self {
        Self {
            method,
            url,
            request: Message {
                headers,
                body: Kept::default(),
            },
            response: None,
            server: None,
            held: None,
            protocol: None,
            server_ip: None,
            call: 0,
            messages: Messages::default(),
            marks: Marks {
                started: Some(started),
                ..Marks::default()
            },
        }
    }

    /// Where the time went, in the order it went. Only what has happened so far.
    pub fn phases(&self) -> Vec<Phase> {
        let marks = &self.marks;
        let mut phases = Vec::new();
        let mut phase = |kind, length: Duration| phases.push(Phase { kind, length });
        let since = |from: Option<Instant>, to: Option<Instant>| {
            to.zip(from)
                .map(|(to, from)| to.saturating_duration_since(from))
        };
        if !marks.held.is_zero() {
            phase(PhaseKind::Held, marks.held);
        }
        let delay = |phase: &mut dyn FnMut(PhaseKind, Duration)| {
            if !marks.delay.is_zero() {
                phase(PhaseKind::Delay, marks.delay);
            }
        };

        let Some(forwarded) = marks.forwarded else {
            // Nothing went to the server.
            if let Some(total) = since(marks.started, marks.delivered) {
                let own = total.saturating_sub(marks.held + marks.delay);
                phase(PhaseKind::Mockeca, own);
                delay(&mut phase);
            }
            return phases;
        };
        let mut sending = forwarded;
        if let Some(opened) = marks.connection.filter(|opened| opened.at >= forwarded) {
            phase(PhaseKind::Dns, opened.dns);
            phase(PhaseKind::Connect, opened.tcp);
            if let Some(tls) = opened.tls {
                phase(PhaseKind::Tls, tls);
            }
            sending = opened.at;
        }
        let sent = marks.sent.map_or(sending, |sent| sent.max(sending));
        if let Some(responded) = marks.responded {
            let sent = sent.min(responded);
            phase(PhaseKind::Send, sent.saturating_duration_since(sending));
            phase(PhaseKind::Wait, responded.saturating_duration_since(sent));
            delay(&mut phase);
            // The delay and any wait at the popup come between the answer and the app.
            if let Some(download) = since(marks.delivered, marks.ended) {
                phase(PhaseKind::Download, download);
            }
        }
        phases
    }

    /// The parameters of the address, decoded, in their order.
    pub fn query(&self) -> Vec<(String, String)> {
        let Some((_, query)) = self.url.split_once('?') else {
            return Vec::new();
        };
        let decoded = |text: &str| {
            let text = text.replace('+', " ");
            percent_decode_str(&text).decode_utf8_lossy().into_owned()
        };
        query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                (decoded(name), decoded(value))
            })
            .collect()
    }

    /// The request as a `curl` command, with its secrets hidden: it is made to be copied.
    pub fn curl(&self, mask: &Mask) -> String {
        let mut command = String::from("curl");
        let text = self.request.text();
        let has_body = !matches!(text, Text::Empty);
        if self.method != Method::GET || has_body {
            let _ = write!(command, " -X {}", self.method);
        }
        let _ = write!(command, " {}", quoted(&mask.target(&self.url)));
        let mut compressed = false;
        for (name, value) in mask.headers(&self.request.header_list()) {
            // `curl` writes these itself.
            if [HOST, CONTENT_LENGTH, CONNECTION]
                .iter()
                .any(|own| name == own.as_str())
            {
                continue;
            }
            if name == ACCEPT_ENCODING.as_str() {
                compressed = true;
                continue;
            }
            let _ = write!(command, " \\\n  -H {}", quoted(&format!("{name}: {value}")));
        }
        if compressed {
            command.push_str(" \\\n  --compressed");
        }
        match text {
            Text::Empty => {}
            Text::Text(body) => {
                let _ = write!(command, " \\\n  --data-raw {}", quoted(&mask.body(&body)));
            }
            Text::Binary => command.push_str("\n# The body is not text and is left out."),
            Text::NotKept => command.push_str("\n# The body is too large and is left out."),
        }
        command
    }

    /// The bytes of body it holds.
    fn weight(&self) -> usize {
        let answers = [&self.response, &self.server, &self.held];
        let answers = answers.into_iter().flatten();
        let answers: usize = answers.map(|answer| answer.message.body.bytes.len()).sum();
        self.request.body.bytes.len() + answers + self.messages.weight()
    }

    fn let_go_of_bodies(&mut self) {
        self.request.body.bytes = Bytes::new();
        for message in &mut self.messages.kept {
            message.data = Bytes::new();
        }
        let answers = [&mut self.response, &mut self.server, &mut self.held];
        for answer in answers.into_iter().flatten() {
            answer.message.body.bytes = Bytes::new();
        }
    }
}

/// One word for a POSIX shell.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The exchanges that are remembered, by id.
#[derive(Debug)]
pub struct Captures {
    records: BTreeMap<u64, Record>,
    bytes: usize,
    /// The most exchanges remembered.
    limit: usize,
}

impl Default for Captures {
    fn default() -> Self {
        Self {
            records: BTreeMap::new(),
            bytes: 0,
            limit: COUNT_LIMIT,
        }
    }
}

impl Captures {
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        self.trim(limit, TOTAL_LIMIT);
    }

    pub fn insert(&mut self, id: u64, record: Record) {
        self.bytes += record.weight();
        self.records.insert(id, record);
        self.trim(self.limit, TOTAL_LIMIT);
    }

    /// Changes one that is still remembered.
    pub fn change(&mut self, id: u64, change: impl FnOnce(&mut Record)) {
        let Some(record) = self.records.get_mut(&id) else {
            return;
        };
        let before = record.weight();
        change(record);
        self.bytes = self.bytes - before + record.weight();
        self.trim(self.limit, TOTAL_LIMIT);
    }

    pub fn get(&self, id: u64) -> Option<&Record> {
        self.records.get(&id)
    }

    pub fn clear(&mut self) {
        self.records.clear();
        self.bytes = 0;
    }

    pub fn remove(&mut self, id: u64) {
        if let Some(record) = self.records.remove(&id) {
            self.bytes -= record.weight();
        }
    }

    fn trim(&mut self, count: usize, bytes: usize) {
        while self.records.len() > count {
            if let Some((_, record)) = self.records.pop_first() {
                self.bytes -= record.weight();
            }
        }
        let mut records = self.records.values_mut();
        while self.bytes > bytes {
            let Some(record) = records.next() else { break };
            self.bytes -= record.weight();
            record.let_go_of_bodies();
        }
    }
}

#[cfg(test)]
mod tests {
    use hudsucker::hyper::header::{HeaderName, HeaderValue};

    use super::*;

    fn record(url: &str, headers: &[(&'static str, &'static str)], body: &'static str) -> Record {
        let headers = headers
            .iter()
            .map(|(name, value)| {
                (
                    HeaderName::from_static(name),
                    HeaderValue::from_static(value),
                )
            })
            .collect();
        let method = if body.is_empty() {
            Method::GET
        } else {
            Method::POST
        };
        let mut record = Record::new(method, url.to_owned(), headers, Instant::now());
        record.request.body = Kept::whole(Bytes::from_static(body.as_bytes()));
        record
    }

    #[test]
    fn a_curl_command_hides_secrets_and_quotes_for_the_shell() {
        let record = record(
            "https://api.example.com/v1/pay?access_token=abc&page=2",
            &[
                ("host", "api.example.com"),
                ("authorization", "Bearer abc"),
                ("accept-encoding", "gzip"),
                ("x-note", "it's here"),
                ("content-length", "33"),
            ],
            r#"{"password":"abc","amount":8.90}"#,
        );

        assert_eq!(
            record.curl(&Mask::default()),
            [
                "curl -X POST 'https://api.example.com/v1/pay?access_token=(hidden)&page=2'",
                "  -H 'authorization: (hidden)'",
                r"  -H 'x-note: it'\''s here'",
                "  --compressed",
                r#"  --data-raw '{"password":"(hidden)","amount":8.90}'"#,
            ]
            .join(" \\\n")
        );
    }

    #[test]
    fn the_parameters_of_an_address_are_read() {
        let record = record("http://localhost/a?q=a+b%26c&flag&&n=1", &[], "");
        let query = record.query();
        let query: Vec<_> = query
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();

        assert_eq!(query, [("q", "a b&c"), ("flag", ""), ("n", "1")]);
    }

    #[test]
    fn a_plain_get_is_short() {
        let record = record("http://localhost/a", &[], "");

        assert_eq!(record.curl(&Mask::default()), "curl 'http://localhost/a'");
    }

    #[test]
    fn a_body_says_what_it_is() {
        let text = record("http://localhost/", &[], "hi").request;
        let mut binary = text.clone();
        binary.body = Kept::whole(Bytes::from_static(&[0xff, 0xfe]));
        let large = Message {
            body: Kept::whole(Bytes::from(vec![b'a'; BODY_LIMIT + 1])),
            ..Message::default()
        };

        assert_eq!(text.text(), Text::Text("hi".to_owned()));
        assert_eq!(binary.text(), Text::Binary);
        assert_eq!(large.text(), Text::NotKept);
        assert_eq!(large.body.size, BODY_LIMIT as u64 + 1);
        assert_eq!(Message::default().text(), Text::Empty);
    }

    #[test]
    fn the_oldest_go_first_when_there_is_no_room() {
        let mut captures = Captures::default();
        for id in 1..=4 {
            captures.insert(id, record("http://localhost/", &[], "12345678"));
        }

        captures.trim(3, 20);

        assert!(captures.get(1).is_none());
        let bytes = |id| captures.get(id).unwrap().request.body.bytes.len();
        assert_eq!((bytes(2), bytes(3), bytes(4)), (0, 8, 8));
        assert_eq!(captures.get(2).unwrap().request.text(), Text::NotKept);
    }

    #[test]
    fn the_time_of_an_exchange_is_told_apart() {
        let start = Instant::now();
        let at = |ms| Some(start + Duration::from_millis(ms));
        let phases = |marks: Marks| {
            let mut record = record("http://localhost/", &[], "");
            record.marks = marks;
            record
                .phases()
                .into_iter()
                .map(|phase| (phase.kind, phase.length.as_millis()))
                .collect::<Vec<_>>()
        };
        let mut marks = Marks {
            started: at(0),
            forwarded: at(10),
            sent: at(41),
            responded: at(141),
            delivered: at(141),
            ended: at(144),
            connection: Some(Opened {
                dns: Duration::from_millis(2),
                tcp: Duration::from_millis(9),
                tls: Some(Duration::from_millis(14)),
                at: at(35).unwrap(),
            }),
            ..Marks::default()
        };

        use PhaseKind::{Connect, Delay, Dns, Download, Held, Mockeca, Send, Tls, Wait};
        assert_eq!(
            phases(marks.clone()),
            [
                (Dns, 2),
                (Connect, 9),
                (Tls, 14),
                (Send, 6),
                (Wait, 100),
                (Download, 3)
            ]
        );
        // A connection that was there already takes no time.
        marks.connection = marks.connection.map(|opened| Opened {
            at: at(5).unwrap(),
            ..opened
        });
        assert_eq!(phases(marks), [(Send, 31), (Wait, 100), (Download, 3)]);
        // A mock: what Mockeca took, and the delay.
        let mocked = Marks {
            started: at(0),
            delivered: at(5003),
            delay: Duration::from_secs(2),
            held: Duration::from_secs(3),
            ..Marks::default()
        };
        assert_eq!(phases(mocked), [(Held, 3000), (Mockeca, 3), (Delay, 2000)]);
    }
}
