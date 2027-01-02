//! The steps of the log, as the app reads them.

use mockeca_core::{proxy::Step, session::Source};

/// [`Step`] as the app sees it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum LogStep {
    /// The host is read.
    Host,
    Endpoint {
        id: Option<String>,
    },
    RequestBreakpoint {
        stopped: bool,
    },
    /// Who chose the answer; none when the mocks are off.
    Choice {
        by: Option<ChosenBy>,
    },
    Forwarded,
    Received {
        status: u16,
    },
    Mocked {
        name: String,
    },
    Rule {
        name: Option<String>,
    },
    Changed {
        status: Option<u16>,
        body: bool,
        wait_ms: u64,
        dropped: bool,
    },
    ResponseBreakpoint {
        stopped: bool,
    },
    Delivered {
        delay_ms: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ChosenBy {
    Popup,
    DeviceScenario { name: String },
    Scenario { name: String },
    Endpoint,
    Unmatched,
}

impl From<Source> for ChosenBy {
    fn from(source: Source) -> Self {
        match source {
            Source::Popup => Self::Popup,
            Source::DeviceScenario(name) => Self::DeviceScenario { name },
            Source::Scenario(name) => Self::Scenario { name },
            Source::Endpoint => Self::Endpoint,
            Source::Unmatched => Self::Unmatched,
        }
    }
}

impl From<Step> for LogStep {
    fn from(step: Step) -> Self {
        match step {
            Step::Host => Self::Host,
            Step::Endpoint(id) => Self::Endpoint { id },
            Step::RequestBreakpoint(stopped) => Self::RequestBreakpoint { stopped },
            Step::Choice(source) => Self::Choice {
                by: source.map(ChosenBy::from),
            },
            Step::Forwarded => Self::Forwarded,
            Step::Received { status } => Self::Received { status },
            Step::Mocked(name) => Self::Mocked { name },
            Step::Rule(name) => Self::Rule { name },
            Step::Changed {
                status,
                body,
                wait_ms,
                dropped,
            } => Self::Changed {
                status,
                body,
                wait_ms,
                dropped,
            },
            Step::ResponseBreakpoint(stopped) => Self::ResponseBreakpoint { stopped },
            Step::Delivered { delay_ms } => Self::Delivered { delay_ms },
        }
    }
}
