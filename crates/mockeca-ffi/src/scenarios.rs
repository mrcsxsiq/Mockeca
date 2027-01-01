//! The scenarios of the open project, as the table of the app lists and edits them.

use std::collections::HashMap;

use mockeca_core::project::{Choice, RuleSet, Scenario};

use crate::{Engine, EngineError, UnmatchedPolicy, failed, lock};

/// Who answers an endpoint in a scenario.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ScenarioChoice {
    Real,
    Mock { id: String },
    ServerError,
    NoConnection,
    Breakpoint,
}

/// Which rules stay on in a scenario.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ScenarioRules {
    Project,
    Off,
    Only { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScenarioDetails {
    pub name: String,
    /// By endpoint id. One that is not named goes to the server.
    pub choices: HashMap<String, ScenarioChoice>,
    pub unmatched: UnmatchedPolicy,
    pub rules: ScenarioRules,
}

#[uniffi::export]
impl Engine {
    /// The scenarios of the open project, in its order.
    pub fn scenarios(&self) -> Vec<ScenarioDetails> {
        let proxy = lock(&self.proxy);
        let scenarios = proxy.as_ref().map(|proxy| proxy.scenarios());
        scenarios
            .unwrap_or_default()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// Adds a scenario that leaves everything to the server, and returns its name.
    pub fn create_scenario(&self, name: &str) -> Result<String, EngineError> {
        self.edit(|project| Ok(project.new_scenario(name)))
    }

    /// Copies the scenario `of`, and returns the name of the copy.
    pub fn duplicate_scenario(&self, of: &str, name: &str) -> Result<String, EngineError> {
        self.edit(|project| project.duplicate_scenario(of, name))
    }

    /// Changes the scenario called `name`, its name too.
    pub fn change_scenario(
        &self,
        name: &str,
        scenario: ScenarioDetails,
    ) -> Result<(), EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        proxy.change_scenario(name, scenario.into()).map_err(failed)
    }

    pub fn remove_scenario(&self, name: &str) -> Result<(), EngineError> {
        self.edit(|project| project.remove_scenario(name))
    }
}

impl From<Scenario> for ScenarioDetails {
    fn from(scenario: Scenario) -> Self {
        let choices = scenario.choices.into_iter().map(|(endpoint, choice)| {
            let choice = match choice {
                Choice::Real => ScenarioChoice::Real,
                Choice::Mock(id) => ScenarioChoice::Mock { id },
                Choice::ServerError => ScenarioChoice::ServerError,
                Choice::NoConnection => ScenarioChoice::NoConnection,
                Choice::Breakpoint => ScenarioChoice::Breakpoint,
            };
            (endpoint, choice)
        });
        Self {
            name: scenario.name,
            choices: choices.collect(),
            unmatched: scenario.unmatched.into(),
            rules: match scenario.rules {
                RuleSet::Project => ScenarioRules::Project,
                RuleSet::None => ScenarioRules::Off,
                RuleSet::Only(id) => ScenarioRules::Only { id },
            },
        }
    }
}

impl From<ScenarioDetails> for Scenario {
    fn from(scenario: ScenarioDetails) -> Self {
        let choices = scenario.choices.into_iter().map(|(endpoint, choice)| {
            let choice = match choice {
                ScenarioChoice::Real => Choice::Real,
                ScenarioChoice::Mock { id } => Choice::Mock(id),
                ScenarioChoice::ServerError => Choice::ServerError,
                ScenarioChoice::NoConnection => Choice::NoConnection,
                ScenarioChoice::Breakpoint => Choice::Breakpoint,
            };
            (endpoint, choice)
        });
        Self {
            name: scenario.name,
            choices: choices.collect(),
            unmatched: scenario.unmatched.into(),
            rules: match scenario.rules {
                ScenarioRules::Project => RuleSet::Project,
                ScenarioRules::Off => RuleSet::None,
                ScenarioRules::Only { id } => RuleSet::Only(id),
            },
        }
    }
}
