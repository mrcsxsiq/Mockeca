//! What the types cannot say: ids that point to something, and numbers in range.

use std::{collections::HashSet, path::Path};

use hudsucker::hyper::{
    StatusCode,
    header::{HeaderName, HeaderValue},
};

use crate::rules;

use super::{
    Action, Choice, Endpoint, Mock, MockBody, Op, Project, ProjectError, REAL, RULES, Respond,
    RuleSet, SCENARIOS, SETTINGS, VERSION, endpoint_file, file_path,
};

pub fn version(file: &str, version: u32) -> Result<(), ProjectError> {
    if version == VERSION {
        return Ok(());
    }
    let reason = format!("version {version} is not known; this Mockeca reads version {VERSION}");
    Err(ProjectError::new(file, reason))
}

impl Project {
    pub(super) fn validate(&self) -> Result<(), ProjectError> {
        version(SETTINGS, self.settings.version)?;
        for (id, endpoint) in &self.endpoints {
            let file = endpoint_file(id);
            version(&file, endpoint.version)?;
            validate_endpoint(endpoint).map_err(|reason| ProjectError::new(file, reason))?;
        }
        self.validate_rules()
            .map_err(|reason| ProjectError::new(RULES, reason))?;
        self.validate_scenarios()
            .map_err(|reason| ProjectError::new(SCENARIOS, reason))
    }

    /// The files that mocks point to exist, and are inside the project.
    pub(super) fn check_files(&self, folder: &Path) -> Result<(), ProjectError> {
        for (id, endpoint) in &self.endpoints {
            for mock in &endpoint.mocks {
                if let Some(MockBody::File { file }) = &mock.body {
                    file_path(folder, file)
                        .map_err(|error| ProjectError::new(endpoint_file(id), error.to_string()))?;
                }
            }
        }
        Ok(())
    }

    fn validate_rules(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for rule in &self.rules {
            if !ids.insert(&rule.id) {
                return Err(format!("two rules have the id `{}`", rule.id));
            }
            let unnamed = rule.conditions.iter().any(|condition| {
                condition.field.takes_name() && condition.name.as_deref().unwrap_or("").is_empty()
            });
            if unnamed {
                return Err(format!(
                    "a condition of the rule `{}` needs a name",
                    rule.id
                ));
            }
            let unread = rule.conditions.iter().any(|condition| {
                condition.op == Op::Matches && rules::expression(condition).is_none()
            });
            if unread {
                return Err(format!(
                    "the rule `{}` has a regular expression that cannot be read",
                    rule.id
                ));
            }
            for action in &rule.actions {
                if let Action::SetStatus { status } = action
                    && StatusCode::from_u16(*status).is_err()
                {
                    return Err(format!(
                        "the rule `{}` sets the status {status}, which is not one",
                        rule.id
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_scenarios(&self) -> Result<(), String> {
        let mut names = HashSet::new();
        for scenario in &self.scenarios {
            let name = &scenario.name;
            if !names.insert(name) {
                return Err(format!("two scenarios are named `{name}`"));
            }
            for (id, choice) in &scenario.choices {
                let endpoint = self.endpoints.get(id).ok_or_else(|| {
                    format!("the scenario `{name}` names the endpoint `{id}`, which is not there")
                })?;
                if let Choice::Mock(mock) = choice
                    && endpoint.mock(mock).is_none()
                {
                    return Err(format!(
                        "the scenario `{name}` names the mock `{mock}`, which `{id}` does not have"
                    ));
                }
            }
            if let RuleSet::Only(rule) = &scenario.rules
                && !self.rules.iter().any(|known| known.id == *rule)
            {
                return Err(format!(
                    "the scenario `{name}` names the rule `{rule}`, which is not there"
                ));
            }
        }
        Ok(())
    }
}

/// The status and the headers of a mock can be sent.
fn validate_answer(mock: &Mock) -> Result<(), String> {
    let id = &mock.id;
    if let Some(status) = mock.status
        && StatusCode::from_u16(status).is_err()
    {
        return Err(format!(
            "the mock `{id}` has the status {status}, which is not one"
        ));
    }
    for (name, value) in &mock.headers {
        if HeaderName::from_bytes(name.as_bytes()).is_err() || HeaderValue::from_str(value).is_err()
        {
            return Err(format!(
                "the mock `{id}` has a header that cannot be sent: `{name}`"
            ));
        }
    }
    Ok(())
}

fn validate_endpoint(endpoint: &Endpoint) -> Result<(), String> {
    if !endpoint.path.starts_with('/') {
        return Err("the path must start with `/`".to_owned());
    }
    let mut ids = HashSet::new();
    for mock in &endpoint.mocks {
        if mock.id == REAL {
            return Err(format!(
                "`{REAL}` means the real server: a mock cannot be it"
            ));
        }
        if !ids.insert(&mock.id) {
            return Err(format!("two mocks have the id `{}`", mock.id));
        }
        validate_answer(mock)?;
    }
    for answer in endpoint.respond.answers() {
        if answer != REAL && endpoint.mock(answer).is_none() {
            return Err(format!(
                "`use` names the mock `{answer}`, which is not there"
            ));
        }
    }
    match &endpoint.respond {
        Respond::Sequence { steps, .. }
            if steps.is_empty() || steps.iter().any(|step| step.times == 0) =>
        {
            Err("a sequence needs steps, each one at least once".to_owned())
        }
        Respond::Random { choices, .. }
            if choices
                .iter()
                .map(|choice| u32::from(choice.percent))
                .sum::<u32>()
                > 100 =>
        {
            Err("the percentages add up to more than 100".to_owned())
        }
        _ => Ok(()),
    }
}
