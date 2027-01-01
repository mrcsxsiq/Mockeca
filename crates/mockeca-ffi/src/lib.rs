//! Surface of the engine that the macOS app calls.

uniffi::setup_scaffolding!();

/// Version of the engine linked into the app.
#[uniffi::export]
pub fn engine_version() -> String {
    mockeca_core::version().to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_the_engine_version() {
        assert_eq!(super::engine_version(), mockeca_core::version());
    }
}
