//! Which hosts Mockeca reads: the first step of what happens to a request (SPEC section 3).

use serde::{Deserialize, Serialize};

/// What to do with the traffic of a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostAction {
    /// Decrypt it. Everything else in the product applies only to these hosts.
    Read,
    /// Tunnel it without decrypting.
    PassThrough,
    /// Refuse it.
    Block,
}

/// The hosts listed in Settings. A host that is not listed passes through.
#[derive(Debug, Clone)]
pub struct HostPolicy {
    listed: Vec<(String, HostAction)>,
}

impl Default for HostPolicy {
    /// Apple and Google services are listed, so that it shows that they are left alone.
    fn default() -> Self {
        let mut policy = Self { listed: Vec::new() };
        policy.set("*.apple.com", HostAction::PassThrough);
        policy.set("*.googleapis.com", HostAction::PassThrough);
        policy
    }
}

impl HostPolicy {
    /// A policy that lists no host, not even those of the default one.
    pub fn nothing() -> Self {
        Self { listed: Vec::new() }
    }

    /// What is listed, in the order it was.
    pub fn listed(&self) -> impl Iterator<Item = (&str, HostAction)> {
        let listed = self.listed.iter();
        listed.map(|(pattern, action)| (pattern.as_str(), *action))
    }

    pub fn remove(&mut self, pattern: &str) {
        let pattern = normalized(pattern);
        self.listed.retain(|(listed, _)| *listed != pattern);
    }

    /// Lists `pattern`: a host, or `*.` and a domain for all of its subdomains.
    pub fn set(&mut self, pattern: &str, action: HostAction) {
        let pattern = normalized(pattern);
        self.listed.retain(|(listed, _)| *listed != pattern);
        self.listed.push((pattern, action));
    }

    /// A host written in full wins over a wildcard, and a longer wildcard over a shorter one.
    pub fn action(&self, host: &str) -> HostAction {
        self.listing(host).unwrap_or(HostAction::PassThrough)
    }

    /// Whether `host` is listed, as itself or through a wildcard.
    pub fn is_listed(&self, host: &str) -> bool {
        self.listing(host).is_some()
    }

    fn listing(&self, host: &str) -> Option<HostAction> {
        let host = normalized(host);
        let exact = self.listed.iter().find(|(pattern, _)| *pattern == host);
        let wildcard = || {
            self.listed
                .iter()
                .filter(|(pattern, _)| {
                    // Keeps the dot, so that `*.example.com` does not cover `badexample.com`.
                    pattern
                        .strip_prefix('*')
                        .is_some_and(|domain| domain.starts_with('.') && host.ends_with(domain))
                })
                .max_by_key(|(pattern, _)| pattern.len())
        };

        exact.or_else(wildcard).map(|(_, action)| *action)
    }
}

/// Names are compared without case, brackets of IPv6 addresses or the final dot.
pub(crate) fn normalized(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_that_is_not_listed_passes_through() {
        let policy = HostPolicy::default();

        assert_eq!(policy.action("api.example.com"), HostAction::PassThrough);
        assert!(!policy.is_listed("api.example.com"));
        assert!(policy.is_listed("gs.apple.com"));
    }

    #[test]
    fn a_listed_host_follows_its_action_whatever_its_case() {
        let mut policy = HostPolicy::default();
        policy.set("API.Example.com", HostAction::Read);
        policy.set("[::1]", HostAction::Block);

        assert_eq!(policy.action("api.example.com."), HostAction::Read);
        assert_eq!(policy.action("::1"), HostAction::Block);
    }

    #[test]
    fn a_wildcard_covers_subdomains_only() {
        let mut policy = HostPolicy::default();
        policy.set("*.example.com", HostAction::Read);

        assert_eq!(policy.action("a.b.example.com"), HostAction::Read);
        assert_eq!(policy.action("example.com"), HostAction::PassThrough);
        assert_eq!(policy.action("badexample.com"), HostAction::PassThrough);
    }

    #[test]
    fn the_more_specific_listing_wins() {
        let mut policy = HostPolicy::default();
        policy.set("*.example.com", HostAction::Block);
        policy.set("*.api.example.com", HostAction::PassThrough);
        policy.set("v2.api.example.com", HostAction::Read);
        policy.set("maps.googleapis.com", HostAction::Read);

        assert_eq!(policy.action("www.example.com"), HostAction::Block);
        assert_eq!(policy.action("v1.api.example.com"), HostAction::PassThrough);
        assert_eq!(policy.action("v2.api.example.com"), HostAction::Read);
        assert_eq!(policy.action("maps.googleapis.com"), HostAction::Read);
        assert_eq!(
            policy.action("fonts.googleapis.com"),
            HostAction::PassThrough
        );
    }

    #[test]
    fn listing_a_pattern_again_replaces_it() {
        let mut policy = HostPolicy::default();
        policy.set("*.apple.com", HostAction::Read);

        assert_eq!(policy.action("www.apple.com"), HostAction::Read);
    }
}
