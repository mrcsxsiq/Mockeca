//! What the files of a project hold (SPEC section 11).
//!
//! The order of the fields is the order of the keys on disk. A name that no file knows is an
//! error, so that a typo in a file written by hand does not pass unnoticed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::hosts::HostAction;

/// The version every file of a project states.
pub const VERSION: u32 = 1;

/// The value of `use` that means the real server. No mock can have it as its id.
pub const REAL: &str = "real";

/// `project.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub version: u32,
    #[serde(default)]
    pub hosts: Vec<Host>,
    /// What happens to a request with no mock selected.
    #[serde(default)]
    pub unmatched: Unmatched,
    /// Names to hide besides the default ones (SPEC section 9).
    #[serde(default)]
    pub mask: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            hosts: Vec::new(),
            unmatched: Unmatched::default(),
            mask: Vec::new(),
        }
    }
}

/// A host, or `*.` and a domain, and what to do with its traffic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub pattern: String,
    pub action: HostAction,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "camelCase", deny_unknown_fields)]
pub enum Unmatched {
    /// Send it to the server.
    #[default]
    Pass,
    /// Answer with this status and a body that says there is no mock.
    Error {
        #[serde(default = "not_implemented")]
        status: u16,
    },
    /// Break the connection.
    Drop,
    /// Stop it and ask.
    Breakpoint,
}

/// `endpoints/<id>.json`: a method and a path, with the answers kept for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub version: u32,
    pub method: String,
    /// Without one, the endpoint is the same on every host of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub path: String,
    #[serde(default, rename = "match")]
    pub matching: Match,
    #[serde(default)]
    pub respond: Respond,
    #[serde(default)]
    pub breakpoint: Stops,
    #[serde(default)]
    pub mocks: Vec<Mock>,
}

impl Endpoint {
    pub fn mock(&self, id: &str) -> Option<&Mock> {
        self.mocks.iter().find(|mock| mock.id == id)
    }
}

/// What a request must have, besides the method and the path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "camelCase", deny_unknown_fields)]
pub enum Match {
    #[default]
    Path,
    /// These query parameters, with these values. Others do not count.
    Query { params: BTreeMap<String, String> },
    /// A field of the JSON body, as a dotted path.
    Body { field: String, value: String },
    /// `operationName` of a GraphQL request.
    Graphql { operation: String },
}

/// Who answers, when no scenario says otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum Respond {
    /// No mock: the unmatched policy decides.
    #[serde(rename_all = "camelCase")]
    None {
        #[serde(default)]
        delay_ms: u64,
    },
    /// The real server, even when the unmatched policy says otherwise.
    #[serde(rename_all = "camelCase")]
    Real {
        #[serde(default)]
        delay_ms: u64,
    },
    /// Always the same mock.
    #[serde(rename_all = "camelCase")]
    Fixed {
        #[serde(rename = "use")]
        answer: String,
        /// After one use, the endpoint has no mock again.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        once: bool,
        #[serde(default)]
        delay_ms: u64,
    },
    /// One step after the other.
    #[serde(rename_all = "camelCase")]
    Sequence {
        steps: Vec<Step>,
        #[serde(default)]
        end: SequenceEnd,
        #[serde(default)]
        delay_ms: u64,
    },
    /// A percentage of the calls for each answer. The rest goes to the real server.
    #[serde(rename_all = "camelCase")]
    Random {
        choices: Vec<Chance>,
        #[serde(default)]
        delay_ms: u64,
    },
}

impl Default for Respond {
    fn default() -> Self {
        Self::None { delay_ms: 0 }
    }
}

impl Respond {
    /// The delay of the endpoint, which also applies to the real server.
    pub fn delay_ms(&self) -> u64 {
        match self {
            Self::None { delay_ms }
            | Self::Real { delay_ms }
            | Self::Fixed { delay_ms, .. }
            | Self::Sequence { delay_ms, .. }
            | Self::Random { delay_ms, .. } => *delay_ms,
        }
    }

    pub fn delay_ms_mut(&mut self) -> &mut u64 {
        match self {
            Self::None { delay_ms }
            | Self::Real { delay_ms }
            | Self::Fixed { delay_ms, .. }
            | Self::Sequence { delay_ms, .. }
            | Self::Random { delay_ms, .. } => delay_ms,
        }
    }

    /// Every `use` of the mode: ids of mocks, or [`REAL`].
    pub fn answers(&self) -> Vec<&str> {
        match self {
            Self::None { .. } | Self::Real { .. } => Vec::new(),
            Self::Fixed { answer, .. } => vec![answer],
            Self::Sequence { steps, .. } => steps.iter().map(|step| step.answer.as_str()).collect(),
            Self::Random { choices, .. } => choices
                .iter()
                .map(|choice| choice.answer.as_str())
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(rename = "use")]
    pub answer: String,
    #[serde(default = "one")]
    pub times: u32,
}

/// What a sequence does after its last step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SequenceEnd {
    #[default]
    Stay,
    Restart,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chance {
    #[serde(rename = "use")]
    pub answer: String,
    pub percent: u8,
}

/// Where to stop the calls of an endpoint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stops {
    #[serde(default)]
    pub request: bool,
    #[serde(default)]
    pub response: bool,
}

/// An editable answer, or a network failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mock {
    pub id: String,
    pub name: String,
    /// 200 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default)]
    pub delay_ms: u64,
    /// A list, since order and repeated names matter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<MockBody>,
    /// Set on a mock that answers with no response at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum MockBody {
    /// Kept as text, so that it is delivered as it was written.
    Text { text: String },
    /// A file of the `files` folder of the project.
    File { file: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    /// Drop the connection, after the delay.
    NoConnection,
    /// Hold the connection and never answer.
    Timeout,
}

/// `rules.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub version: u32,
    /// The first enabled one that matches wins.
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Without one, any method.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    pub path: String,
    /// Without conditions, the rule always matches.
    #[serde(default, rename = "when")]
    pub conditions: Vec<Condition>,
    #[serde(rename = "then")]
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// How it joins the one before. `and` binds tighter than `or`.
    #[serde(default)]
    pub join: Join,
    pub field: Field,
    /// The header, parameter or cookie, for the fields that have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub op: Op,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Join {
    #[default]
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Status,
    ResponseBody,
    RequestBody,
    RequestHeader,
    Query,
    PathParam,
    Cookie,
    Call,
}

impl Field {
    /// Whether it says which header, parameter or cookie.
    pub fn takes_name(self) -> bool {
        matches!(
            self,
            Self::RequestHeader | Self::Query | Self::PathParam | Self::Cookie
        )
    }

    /// Whether it is known before the server is called.
    pub fn is_of_request(self) -> bool {
        !matches!(self, Self::Status | Self::ResponseBody)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Is,
    IsNot,
    Contains,
    GreaterThan,
    LessThan,
    Exists,
    NotExists,
    Matches,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    SetStatus {
        status: u16,
    },
    ReplaceBody {
        text: String,
    },
    /// `value` is JSON, or else taken as a string.
    ChangeField {
        path: String,
        value: String,
    },
    Wait {
        seconds: u32,
    },
    Drop,
    Breakpoint,
}

/// `scenarios.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenarios {
    pub version: u32,
    #[serde(default)]
    pub scenarios: Vec<Scenario>,
}

/// One choice for each endpoint, that switches many mocks at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    /// By endpoint id. An endpoint left alone means the real server.
    #[serde(default)]
    pub choices: BTreeMap<String, Choice>,
    #[serde(default)]
    pub unmatched: Unmatched,
    #[serde(default)]
    pub rules: RuleSet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    Real,
    /// A mock of the endpoint, by id.
    Mock(String),
    ServerError,
    NoConnection,
    Breakpoint,
}

/// Which rules stay on in a scenario.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleSet {
    /// Those of the project.
    #[default]
    Project,
    None,
    /// One rule, by id.
    Only(String),
}

fn not_implemented() -> u16 {
    501
}

fn one() -> u32 {
    1
}

fn yes() -> bool {
    true
}
