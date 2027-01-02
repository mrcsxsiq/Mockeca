//! The listed hosts, as the Settings of the app show and change them.

use mockeca_core::{
    hosts::HostAction,
    proxy::{HostRule, HostSource},
};

use crate::{Engine, EngineError, failed, lock};

/// What to do with the traffic of a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HostChoice {
    Read,
    PassThrough,
    Block,
}

/// Why a host is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HostOrigin {
    Project,
    Default,
    User,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ListedHost {
    /// A host, or `*.` and a domain.
    pub pattern: String,
    pub choice: HostChoice,
    pub origin: HostOrigin,
}

/// A host the user listed in the app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChosenHost {
    pub pattern: String,
    pub choice: HostChoice,
}

impl From<HostChoice> for HostAction {
    fn from(choice: HostChoice) -> Self {
        match choice {
            HostChoice::Read => Self::Read,
            HostChoice::PassThrough => Self::PassThrough,
            HostChoice::Block => Self::Block,
        }
    }
}

impl From<HostRule> for ListedHost {
    fn from(rule: HostRule) -> Self {
        Self {
            pattern: rule.pattern,
            choice: match rule.action {
                HostAction::Read => HostChoice::Read,
                HostAction::PassThrough => HostChoice::PassThrough,
                HostAction::Block => HostChoice::Block,
            },
            origin: match rule.source {
                HostSource::Project => HostOrigin::Project,
                HostSource::Default => HostOrigin::Default,
                HostSource::User => HostOrigin::User,
            },
        }
    }
}

#[uniffi::export]
impl Engine {
    pub fn listed_hosts(&self) -> Vec<ListedHost> {
        let proxy = lock(&self.proxy);
        let rules = proxy.as_ref().map(|proxy| proxy.host_rules());
        rules
            .unwrap_or_default()
            .into_iter()
            .map(ListedHost::from)
            .collect()
    }

    /// What the user listed, in place of what was chosen before, and the hosts they took off
    /// the list Mockeca starts with.
    pub fn set_user_hosts(&self, chosen: Vec<ChosenHost>, without: Vec<String>) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            let chosen = chosen
                .into_iter()
                .map(|host| (host.pattern, host.choice.into()));
            proxy.set_user_hosts(chosen.collect(), without);
        }
    }

    /// Lists a host in the open project, or stops listing it with none, and writes it.
    pub fn set_project_host(
        &self,
        pattern: &str,
        choice: Option<HostChoice>,
    ) -> Result<(), EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let action = choice.map(HostAction::from);
        proxy.set_project_host(pattern, action).map_err(failed)
    }
}
