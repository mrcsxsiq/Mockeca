//! What is known about a request, for the answers that depend on it.

use std::collections::BTreeMap;

/// A request to a host that is read.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub query: String,
    /// What the pattern of the endpoint captured.
    pub params: BTreeMap<String, String>,
    /// Empty when nothing needed it.
    pub body: String,
    /// Which call of the endpoint this is, from 1.
    pub call: u32,
}
