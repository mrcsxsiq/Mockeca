//! "When this matches, do that", on the response already chosen (SPEC section 5). The first
//! enabled rule that matches is the only one that runs. No network here.

use std::fmt;

use hudsucker::hyper::Uri;
use regex::Regex;

use crate::{
    capture::{Record, Text},
    facts::Facts,
    json_text,
    matching::{PathPattern, query_params},
    project::{Action, Condition, Field, Join, Op, Rule, RuleSet},
};

/// The rules of a project, ready to run.
#[derive(Debug, Default)]
pub struct Rules(Vec<Compiled>);

#[derive(Debug)]
struct Compiled {
    rule: Rule,
    path: PathPattern,
    /// One for each condition, for the ones that match an expression.
    expressions: Vec<Option<Regex>>,
}

/// An answer as the rules see it.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub status: u16,
    /// Decompressed. `None` when it was not read, or cannot be.
    pub body: Option<&'a str>,
}

/// Why a rule does not match a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    Method(String),
    Path(String),
    Status(u16),
    Call(u32),
    Header(String),
    Parameter(String),
    Cookie(String),
    Body,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Method(method) => write!(f, "the method is {method}"),
            Self::Path(path) => write!(f, "the path is {path}"),
            Self::Status(status) => write!(f, "the status is {status}"),
            Self::Call(call) => write!(f, "this is call {call}"),
            Self::Header(name) => write!(f, "the header {name} does not match"),
            Self::Parameter(name) => write!(f, "the parameter {name} does not match"),
            Self::Cookie(name) => write!(f, "the cookie {name} does not match"),
            Self::Body => f.write_str("the body does not match"),
        }
    }
}

/// What a rule does to an answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub status: Option<u16>,
    /// The new body, not compressed.
    pub body: Option<String>,
    /// To wait before delivering, in milliseconds.
    pub wait_ms: u64,
    pub drop: bool,
    /// Stop at a breakpoint.
    pub stop: bool,
}

/// What a rule would do with a captured exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trial {
    /// Why it does not match. `None` when it does.
    pub reason: Option<Reason>,
    /// The answer as it was before any rule.
    pub status: u16,
    pub body: Option<String>,
    /// What the rule does to it. Empty when it does not match.
    pub outcome: Outcome,
}

/// Tries `rule` on an exchange that went through, off or not. `None` when it has no answer.
pub fn try_on(rule: &Rule, record: &Record) -> Option<Trial> {
    let answer = record.server.as_ref().or(record.response.as_ref())?;
    let uri: Uri = record.url.parse().ok()?;
    let text = |message: &crate::capture::Message| match message.text() {
        Text::Text(text) => Some(text),
        _ => None,
    };
    let facts = Facts {
        method: record.method.to_string(),
        path: uri.path().to_owned(),
        headers: record.request.headers.clone(),
        query: uri.query().unwrap_or_default().to_owned(),
        params: Default::default(),
        body: text(&record.request).unwrap_or_default(),
        call: record.call.max(1),
    };
    let body = text(&answer.message);
    let seen = Seen {
        status: answer.status,
        body: body.as_deref(),
    };
    let reason = Rules::why_not(rule, &facts, seen).err();
    let outcome = match reason {
        Some(_) => Outcome::default(),
        None => run(rule, seen.status, seen.body),
    };
    Some(Trial {
        reason,
        status: answer.status,
        body,
        outcome,
    })
}

impl Rules {
    pub fn new(rules: &[Rule]) -> Self {
        let compiled = rules.iter().map(|rule| Compiled {
            rule: rule.clone(),
            path: PathPattern::new(&rule.path),
            expressions: rule.conditions.iter().map(expression).collect(),
        });
        Self(compiled.collect())
    }

    /// The first rule of `set` that matches, now that there is an answer.
    pub fn first(&self, set: &RuleSet, facts: &Facts, seen: Seen) -> Option<&Rule> {
        self.in_scope(set, &facts.method, &facts.path)
            .find(|compiled| compiled.why_not(facts, Some(seen)).is_ok())
            .map(|compiled| &compiled.rule)
    }

    /// The rule that can already be told to be the first that matches, from the request alone.
    /// A rule before it that looks at the response leaves the question open.
    pub fn before_response(&self, set: &RuleSet, facts: &Facts) -> Option<&Rule> {
        for compiled in self.in_scope(set, &facts.method, &facts.path) {
            if compiled.reads(&[Field::Status, Field::ResponseBody]) {
                return None;
            }
            if compiled.why_not(facts, None).is_ok() {
                return Some(&compiled.rule);
            }
        }
        None
    }

    /// Whether telling which rule matches, or running it, takes the body of the request.
    pub fn need_request_body(&self, set: &RuleSet, method: &str, path: &str) -> bool {
        self.in_scope(set, method, path)
            .any(|compiled| compiled.reads(&[Field::RequestBody]))
    }

    /// Whether one of them may hold the request or its answer.
    pub fn may_stop(&self, set: &RuleSet, method: &str, path: &str) -> bool {
        self.in_scope(set, method, path)
            .any(|compiled| compiled.rule.actions.contains(&Action::Breakpoint))
    }

    /// Whether one of them may change or hold an answer.
    pub fn may_act(&self, set: &RuleSet, method: &str, path: &str) -> bool {
        self.in_scope(set, method, path)
            .any(|compiled| !compiled.rule.actions.is_empty())
    }

    /// Whether it takes the body of the response.
    pub fn need_response_body(&self, set: &RuleSet, method: &str, path: &str) -> bool {
        self.in_scope(set, method, path).any(|compiled| {
            let changes = compiled
                .rule
                .actions
                .iter()
                .any(|action| matches!(action, Action::ChangeField { .. }));
            changes || compiled.reads(&[Field::ResponseBody])
        })
    }

    /// Why `rule` does not match, for the tester.
    pub fn why_not(rule: &Rule, facts: &Facts, seen: Seen) -> Result<(), Reason> {
        let compiled = Self::new(std::slice::from_ref(rule));
        let Some(compiled) = compiled.0.first() else {
            return Ok(());
        };
        if !compiled.takes(&facts.method) {
            return Err(Reason::Method(facts.method.clone()));
        }
        if compiled.path.matches(&facts.path).is_none() {
            return Err(Reason::Path(facts.path.clone()));
        }
        compiled.why_not(facts, Some(seen))
    }

    /// The rules of `set` for this method and path, in order. A rule named by a scenario runs
    /// even when it is off in the project.
    fn in_scope<'rules: 'call, 'call>(
        &'rules self,
        set: &'call RuleSet,
        method: &'call str,
        path: &'call str,
    ) -> impl Iterator<Item = &'rules Compiled> + 'call {
        self.0.iter().filter(move |compiled| {
            let chosen = match set {
                RuleSet::Project => compiled.rule.enabled,
                RuleSet::None => false,
                RuleSet::Only(id) => compiled.rule.id == *id,
            };
            chosen && compiled.takes(method) && compiled.path.matches(path).is_some()
        })
    }
}

impl Compiled {
    fn takes(&self, method: &str) -> bool {
        let wanted = self.rule.method.as_deref();
        wanted.is_none_or(|wanted| wanted.eq_ignore_ascii_case(method))
    }

    fn reads(&self, fields: &[Field]) -> bool {
        self.rule
            .conditions
            .iter()
            .any(|condition| fields.contains(&condition.field))
    }

    /// The conditions, once the method and the path are known to fit. `and` joins the one
    /// before, `or` starts a new group, and one whole group is enough.
    fn why_not(&self, facts: &Facts, seen: Option<Seen>) -> Result<(), Reason> {
        let params = self.path.matches(&facts.path).unwrap_or_default();
        let holds: Vec<bool> = self
            .rule
            .conditions
            .iter()
            .zip(&self.expressions)
            .map(|(condition, expression)| {
                let value = value(condition, facts, &params, seen);
                test(condition, value.as_deref(), expression.as_ref())
            })
            .collect();

        let mut group = true;
        for (index, (condition, holds)) in self.rule.conditions.iter().zip(&holds).enumerate() {
            if index > 0 && condition.join == Join::Or {
                if group {
                    return Ok(());
                }
                group = true;
            }
            group &= holds;
        }
        if group {
            return Ok(());
        }

        let first = holds.iter().position(|holds| !holds);
        let Some(condition) = first.and_then(|index| self.rule.conditions.get(index)) else {
            return Ok(());
        };
        let name = condition.name.clone().unwrap_or_default();
        Err(match condition.field {
            Field::Status => Reason::Status(seen.map_or(0, |seen| seen.status)),
            Field::Call => Reason::Call(facts.call),
            Field::RequestHeader => Reason::Header(name),
            Field::Query | Field::PathParam => Reason::Parameter(name),
            Field::Cookie => Reason::Cookie(name),
            Field::ResponseBody | Field::RequestBody => Reason::Body,
        })
    }
}

/// What a condition looks at. Header and path parameter names take any case.
fn value(
    condition: &Condition,
    facts: &Facts,
    params: &std::collections::BTreeMap<String, String>,
    seen: Option<Seen>,
) -> Option<String> {
    let name = condition.name.as_deref().unwrap_or("");
    match condition.field {
        Field::Status => seen.map(|seen| seen.status.to_string()),
        Field::ResponseBody => seen.and_then(|seen| seen.body).map(str::to_owned),
        Field::RequestBody => Some(facts.body.clone()),
        Field::Call => Some(facts.call.to_string()),
        Field::RequestHeader => {
            let values: Vec<_> = facts
                .headers
                .get_all(name)
                .iter()
                .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
                .collect();
            (!values.is_empty()).then(|| values.join(", "))
        }
        Field::Query => query_params(&facts.query)
            .find(|(known, _)| known == name)
            .map(|(_, value)| value),
        Field::PathParam => params
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone()),
        Field::Cookie => cookie(facts, name),
    }
}

fn cookie(facts: &Facts, name: &str) -> Option<String> {
    facts
        .headers
        .get_all("cookie")
        .iter()
        .flat_map(|header| {
            let header = String::from_utf8_lossy(header.as_bytes()).into_owned();
            header
                .split(';')
                .filter_map(|pair| {
                    let (known, value) = pair.split_once('=')?;
                    (known.trim() == name).then(|| value.trim().to_owned())
                })
                .collect::<Vec<_>>()
        })
        .next()
}

fn test(condition: &Condition, value: Option<&str>, expression: Option<&Regex>) -> bool {
    let wanted = condition.value.as_str();
    let text = value.unwrap_or("");
    // A comparison of numbers with something that is not one is false.
    let numbers = || {
        let value: f64 = value?.trim().parse().ok()?;
        let wanted: f64 = wanted.trim().parse().ok()?;
        Some((value, wanted))
    };
    match condition.op {
        Op::Is => value == Some(wanted),
        Op::IsNot => text != wanted,
        Op::Contains => text.contains(wanted),
        Op::GreaterThan => numbers().is_some_and(|(value, wanted)| value > wanted),
        Op::LessThan => numbers().is_some_and(|(value, wanted)| value < wanted),
        Op::Exists => !text.is_empty(),
        Op::NotExists => text.is_empty(),
        Op::Matches => expression.is_some_and(|expression| expression.is_match(text)),
    }
}

/// The expression of a condition. One that cannot be read is refused when a project is loaded,
/// and matches nothing here.
pub fn expression(condition: &Condition) -> Option<Regex> {
    (condition.op == Op::Matches)
        .then(|| Regex::new(&condition.value).ok())
        .flatten()
}

/// What `rule` does to an answer with this status and body. The actions run in order.
pub fn run(rule: &Rule, status: u16, body: Option<&str>) -> Outcome {
    let mut outcome = Outcome::default();
    for action in &rule.actions {
        match action {
            Action::SetStatus { status: new } => {
                outcome.status = (*new != status).then_some(*new);
            }
            Action::ReplaceBody { text } => outcome.body = Some(text.clone()),
            Action::ChangeField { path, value } => {
                let current = outcome.body.as_deref().or(body);
                if let Some(changed) = current.and_then(|text| changed(text, path, value)) {
                    outcome.body = Some(changed);
                }
            }
            Action::Wait { seconds } => {
                outcome.wait_ms = outcome.wait_ms.saturating_add(u64::from(*seconds) * 1000);
            }
            Action::Drop => outcome.drop = true,
            Action::Breakpoint => outcome.stop = true,
        }
    }
    outcome
}

/// `text` with the field at a dotted way set to `value`, which is JSON or else a string. A key
/// that is not there yet is added to its object. Every other byte stays.
///
/// `None` when there is no such place: not JSON, or nothing on the way to the field.
fn changed(text: &str, way: &str, value: &str) -> Option<String> {
    let value = if serde_json::from_str::<serde::de::IgnoredAny>(value).is_ok() {
        value.trim().to_owned()
    } else {
        serde_json::Value::from(value).to_string()
    };
    if let Some(span) = json_text::span_of(text, way) {
        return Some(json_text::splice(text, &[(span, value)]));
    }

    let (parent, key) = match way.rsplit_once('.') {
        Some((parent, key)) => (json_text::span_of(text, parent)?, key),
        None => (
            json_text::find(text, |path, _| path.is_empty())?.pop()?,
            way,
        ),
    };
    let object = &text[parent.clone()];
    if key.is_empty() || !object.starts_with('{') {
        return None;
    }
    let inside = object[1..object.len() - 1].trim_end();
    let comma = if inside.is_empty() { "" } else { "," };
    let key = serde_json::Value::from(key).to_string();
    let after = parent.start + 1 + inside.len();
    let member = format!("{comma}{key}:{value}");
    Some(json_text::splice(text, &[(after..after, member)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(actions: Vec<Action>) -> Rule {
        Rule {
            id: "r".to_owned(),
            name: "Rule".to_owned(),
            enabled: true,
            method: None,
            path: "*".to_owned(),
            conditions: Vec::new(),
            actions,
        }
    }

    fn change(path: &str, value: &str) -> Action {
        Action::ChangeField {
            path: path.to_owned(),
            value: value.to_owned(),
        }
    }

    #[test]
    fn only_the_changed_field_changes() {
        let body = "{ \"items\": [ {\"price\": 8.90, \"id\": 9007199254740993} ] }\n";
        let cases = [
            (
                "items.0.price",
                "null",
                "{ \"items\": [ {\"price\": null, \"id\": 9007199254740993} ] }\n",
            ),
            (
                "items.0.price",
                "free today",
                "{ \"items\": [ {\"price\": \"free today\", \"id\": 9007199254740993} ] }\n",
            ),
            (
                "items.0.new",
                "1.50",
                "{ \"items\": [ {\"price\": 8.90, \"id\": 9007199254740993,\"new\":1.50} ] }\n",
            ),
            (
                "total",
                "2",
                "{ \"items\": [ {\"price\": 8.90, \"id\": 9007199254740993} ],\"total\":2 }\n",
            ),
        ];
        for (path, value, expected) in cases {
            let outcome = run(&rule(vec![change(path, value)]), 200, Some(body));

            assert_eq!(outcome.body.as_deref(), Some(expected), "{path}");
        }
        for path in ["items.4.price", "nothing.here", "items.0.price.cents", ""] {
            let outcome = run(&rule(vec![change(path, "1")]), 200, Some(body));

            assert_eq!(outcome, Outcome::default(), "{path}");
        }
        assert_eq!(
            run(&rule(vec![change("a", "1")]), 200, Some("{}")).body,
            Some(r#"{"a":1}"#.to_owned())
        );
        assert_eq!(
            run(&rule(vec![change("a", "1")]), 200, Some("<p></p>")),
            Outcome::default()
        );
    }

    #[test]
    fn actions_run_in_order() {
        let replace = Action::ReplaceBody {
            text: r#"{"a": 1}"#.to_owned(),
        };
        let actions = vec![
            Action::Wait { seconds: 2 },
            replace,
            change("a", "2"),
            Action::SetStatus { status: 503 },
            Action::Wait { seconds: 1 },
        ];

        let outcome = run(&rule(actions), 200, None);

        assert_eq!(outcome.status, Some(503));
        assert_eq!(outcome.body.as_deref(), Some(r#"{"a": 2}"#));
        assert_eq!(outcome.wait_ms, 3000);
        assert!(!outcome.drop && !outcome.stop);
    }

    #[test]
    fn a_number_comparison_on_something_missing_is_false() {
        for (op, value, expected) in [
            (Op::GreaterThan, None, false),
            (Op::LessThan, None, false),
            (Op::LessThan, Some(""), false),
            (Op::LessThan, Some("abc"), false),
            (Op::LessThan, Some("4.5"), true),
            (Op::GreaterThan, Some("4.5"), false),
        ] {
            let condition = Condition {
                join: Join::And,
                field: Field::Query,
                name: Some("page".to_owned()),
                op,
                value: "5".to_owned(),
            };

            assert_eq!(test(&condition, value, None), expected, "{op:?} {value:?}");
        }
    }
}
