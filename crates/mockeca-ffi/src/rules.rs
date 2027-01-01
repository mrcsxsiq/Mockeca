//! The rules of the open project, as the app lists, edits and tries them.

use mockeca_core::{
    project::{Action, Condition, Field, Join, Op, Rule},
    rules::{Reason, Trial},
};

use crate::{Engine, EngineError, lock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RuleField {
    Status,
    ResponseBody,
    RequestBody,
    RequestHeader,
    Query,
    PathParam,
    Cookie,
    Call,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RuleOp {
    Is,
    IsNot,
    Contains,
    GreaterThan,
    LessThan,
    Exists,
    NotExists,
    Matches,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RuleCondition {
    /// Starts a new group with "or", instead of joining the one before with "and".
    pub starts_group: bool,
    pub field: RuleField,
    /// The header, parameter or cookie; empty for the fields without one.
    pub name: String,
    pub comparison: RuleOp,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RuleAction {
    SetStatus { status: u16 },
    ReplaceBody { text: String },
    ChangeField { path: String, value: String },
    Wait { seconds: u32 },
    Drop,
    Breakpoint,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RuleDetails {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Without one, any method.
    pub method: Option<String>,
    pub path: String,
    pub conditions: Vec<RuleCondition>,
    pub actions: Vec<RuleAction>,
}

/// Why a rule does not match a request.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Mismatch {
    Method { method: String },
    Path { path: String },
    Status { status: u16 },
    Call { call: u32 },
    Header { name: String },
    Parameter { name: String },
    Cookie { name: String },
    Body,
}

/// What a rule would do with a captured request.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RuleTrial {
    /// `None` when the rule matches.
    pub mismatch: Option<Mismatch>,
    /// The answer before any rule.
    pub status: u16,
    pub body: Option<String>,
    /// The answer the app would receive, and what else would happen to it.
    pub result_status: u16,
    pub result_body: Option<String>,
    pub wait_ms: u64,
    pub drops: bool,
    pub stops: bool,
}

#[uniffi::export]
impl Engine {
    /// The rules of the open project, in the order they are tried.
    pub fn rules(&self) -> Vec<RuleDetails> {
        let proxy = lock(&self.proxy);
        let rules = proxy.as_ref().map(|proxy| proxy.rules());
        rules
            .unwrap_or_default()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// Adds a rule, which is off, and returns its id.
    pub fn create_rule(&self, name: &str) -> Result<String, EngineError> {
        self.edit(|project| Ok(project.new_rule(name)))
    }

    /// Changes the rule with the id of `rule`.
    pub fn change_rule(&self, rule: RuleDetails) -> Result<(), EngineError> {
        self.edit(|project| project.set_rule(rule.into()))
    }

    /// Moves a rule so that `to` of the others come before it.
    pub fn move_rule(&self, id: &str, to: u32) -> Result<(), EngineError> {
        self.edit(|project| project.move_rule(id, to as usize))
    }

    pub fn remove_rule(&self, id: &str) -> Result<(), EngineError> {
        self.edit(|project| project.remove_rule(id))
    }

    /// What `rule` would do with the exchange `request`, saved or not. `None` when it has no
    /// answer to try it on.
    pub fn try_rule(&self, rule: RuleDetails, request: u64) -> Option<RuleTrial> {
        let proxy = lock(&self.proxy);
        let trial = proxy.as_ref()?.try_rule(&rule.into(), request)?;
        Some(trial.into())
    }
}

impl From<Trial> for RuleTrial {
    fn from(trial: Trial) -> Self {
        let outcome = trial.outcome;
        Self {
            mismatch: trial.reason.map(Into::into),
            status: trial.status,
            result_status: outcome.status.unwrap_or(trial.status),
            result_body: outcome.body.or_else(|| trial.body.clone()),
            body: trial.body,
            wait_ms: outcome.wait_ms,
            drops: outcome.drop,
            stops: outcome.stop,
        }
    }
}

impl From<Reason> for Mismatch {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::Method(method) => Self::Method { method },
            Reason::Path(path) => Self::Path { path },
            Reason::Status(status) => Self::Status { status },
            Reason::Call(call) => Self::Call { call },
            Reason::Header(name) => Self::Header { name },
            Reason::Parameter(name) => Self::Parameter { name },
            Reason::Cookie(name) => Self::Cookie { name },
            Reason::Body => Self::Body,
        }
    }
}

impl From<Rule> for RuleDetails {
    fn from(rule: Rule) -> Self {
        Self {
            id: rule.id,
            name: rule.name,
            enabled: rule.enabled,
            method: rule.method,
            path: rule.path,
            conditions: rule.conditions.into_iter().map(Into::into).collect(),
            actions: rule.actions.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<RuleDetails> for Rule {
    fn from(rule: RuleDetails) -> Self {
        Self {
            id: rule.id,
            name: rule.name,
            enabled: rule.enabled,
            method: rule.method,
            path: rule.path,
            conditions: rule.conditions.into_iter().map(Into::into).collect(),
            actions: rule.actions.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<Condition> for RuleCondition {
    fn from(condition: Condition) -> Self {
        Self {
            starts_group: condition.join == Join::Or,
            field: match condition.field {
                Field::Status => RuleField::Status,
                Field::ResponseBody => RuleField::ResponseBody,
                Field::RequestBody => RuleField::RequestBody,
                Field::RequestHeader => RuleField::RequestHeader,
                Field::Query => RuleField::Query,
                Field::PathParam => RuleField::PathParam,
                Field::Cookie => RuleField::Cookie,
                Field::Call => RuleField::Call,
            },
            name: condition.name.unwrap_or_default(),
            comparison: match condition.op {
                Op::Is => RuleOp::Is,
                Op::IsNot => RuleOp::IsNot,
                Op::Contains => RuleOp::Contains,
                Op::GreaterThan => RuleOp::GreaterThan,
                Op::LessThan => RuleOp::LessThan,
                Op::Exists => RuleOp::Exists,
                Op::NotExists => RuleOp::NotExists,
                Op::Matches => RuleOp::Matches,
            },
            value: condition.value,
        }
    }
}

impl From<RuleCondition> for Condition {
    fn from(condition: RuleCondition) -> Self {
        let field = match condition.field {
            RuleField::Status => Field::Status,
            RuleField::ResponseBody => Field::ResponseBody,
            RuleField::RequestBody => Field::RequestBody,
            RuleField::RequestHeader => Field::RequestHeader,
            RuleField::Query => Field::Query,
            RuleField::PathParam => Field::PathParam,
            RuleField::Cookie => Field::Cookie,
            RuleField::Call => Field::Call,
        };
        let op = match condition.comparison {
            RuleOp::Is => Op::Is,
            RuleOp::IsNot => Op::IsNot,
            RuleOp::Contains => Op::Contains,
            RuleOp::GreaterThan => Op::GreaterThan,
            RuleOp::LessThan => Op::LessThan,
            RuleOp::Exists => Op::Exists,
            RuleOp::NotExists => Op::NotExists,
            RuleOp::Matches => Op::Matches,
        };
        Self {
            join: if condition.starts_group {
                Join::Or
            } else {
                Join::And
            },
            field,
            name: field.takes_name().then_some(condition.name),
            op,
            // What an operator without a value leaves behind is not written.
            value: match op {
                Op::Exists | Op::NotExists => String::new(),
                _ => condition.value,
            },
        }
    }
}

impl From<Action> for RuleAction {
    fn from(action: Action) -> Self {
        match action {
            Action::SetStatus { status } => Self::SetStatus { status },
            Action::ReplaceBody { text } => Self::ReplaceBody { text },
            Action::ChangeField { path, value } => Self::ChangeField { path, value },
            Action::Wait { seconds } => Self::Wait { seconds },
            Action::Drop => Self::Drop,
            Action::Breakpoint => Self::Breakpoint,
        }
    }
}

impl From<RuleAction> for Action {
    fn from(action: RuleAction) -> Self {
        match action {
            RuleAction::SetStatus { status } => Self::SetStatus { status },
            RuleAction::ReplaceBody { text } => Self::ReplaceBody { text },
            RuleAction::ChangeField { path, value } => Self::ChangeField { path, value },
            RuleAction::Wait { seconds } => Self::Wait { seconds },
            RuleAction::Drop => Self::Drop,
            RuleAction::Breakpoint => Self::Breakpoint,
        }
    }
}
