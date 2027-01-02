//! What the first run asks the engine: the certificate of this Mac.

use mockeca_core::trust;

use crate::{Engine, EngineError, failed, lock};

#[uniffi::export]
impl Engine {
    /// Whether this Mac trusts the certificate of its authority.
    pub fn certificate_trusted(&self) -> bool {
        self.certificate()
            .is_some_and(|certificate| trust::is_trusted(&certificate))
    }

    /// Trusts the certificate. macOS asks for the password, and the call waits for the answer.
    pub fn trust_certificate(&self) -> Result<(), EngineError> {
        let certificate = self
            .certificate()
            .ok_or_else(|| failed("the proxy is not running"))?;
        trust::trust(&certificate).map_err(failed)
    }
}

impl Engine {
    /// A copy, so that nothing stays locked while macOS waits for the user.
    fn certificate(&self) -> Option<String> {
        let proxy = lock(&self.proxy);
        proxy
            .as_ref()
            .map(|proxy| proxy.certificate_pem().to_owned())
    }
}
