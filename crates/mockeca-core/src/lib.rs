//! The Mockeca engine. It never depends on user interface code.

pub mod android;
pub mod approvals;
pub mod ca;
pub mod capture;
pub mod devices;
mod dynamic;
pub mod edit;
pub mod editor;
mod encoding;
pub mod export;
pub mod facts;
pub mod hosts;
pub mod import;
mod json_text;
pub mod lan;
pub mod mask;
pub mod matching;
mod mock;
pub mod next;
pub mod project;
pub mod proxy;
pub mod recordings;
pub mod rules;
pub mod secrets;
pub mod session;
pub mod simulator;
pub mod system_proxy;
pub mod trust;
pub mod undo;

/// Version of the engine, as declared by the workspace.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_semantic() {
        let parts: Vec<&str> = super::version().split('.').collect();

        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|part| part.parse::<u64>().is_ok()));
    }
}
