//! The Mockeca engine. It never depends on user interface code.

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

pub fn probe( v: &Vec<u8>)->bool{ v.len() == 0 }
