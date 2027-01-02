//! Makes the user of this Mac trust the certificate of its authority, so that what runs on the
//! Mac can be read over HTTPS.

use rustls_pki_types::{CertificateDer, pem::PemObject};

/// The Mac did not take the certificate. The message says why.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct TrustError(String);

/// Whether the user of this account trusts the certificate. It changes nothing.
pub fn is_trusted(certificate_pem: &str) -> bool {
    der(certificate_pem).is_ok_and(|certificate| system::is_trusted(&certificate))
}

/// Keeps the certificate in the login keychain and trusts it for this user. macOS asks for the
/// password of the account, and waits for the answer.
pub fn trust(certificate_pem: &str) -> Result<(), TrustError> {
    system::trust(&der(certificate_pem)?)
}

fn der(certificate_pem: &str) -> Result<CertificateDer<'static>, TrustError> {
    CertificateDer::from_pem_slice(certificate_pem.as_bytes())
        .map_err(|_| TrustError("that is not a certificate".to_owned()))
}

#[cfg(target_os = "macos")]
mod system {
    use security_framework::{
        certificate::SecCertificate,
        trust_settings::{Domain, TrustSettings, TrustSettingsForCertificate},
    };

    use super::{CertificateDer, TrustError};

    /// `errSecDuplicateItem`.
    const ALREADY_THERE: i32 = -25299;

    pub fn is_trusted(certificate: &CertificateDer<'_>) -> bool {
        SecCertificate::from_der(certificate).is_ok_and(|certificate| {
            let settings = TrustSettings::new(Domain::User);
            let found = settings.tls_trust_settings_for_certificate(&certificate);
            matches!(found, Ok(Some(TrustSettingsForCertificate::TrustRoot)))
        })
    }

    pub fn trust(certificate: &CertificateDer<'_>) -> Result<(), TrustError> {
        let failed = |error: security_framework::base::Error| TrustError(error.to_string());
        let certificate = SecCertificate::from_der(certificate).map_err(failed)?;
        match certificate.add_to_keychain(None) {
            Err(error) if error.code() != ALREADY_THERE => return Err(failed(error)),
            _ => {}
        }
        TrustSettings::new(Domain::User)
            .set_trust_settings_always(&certificate)
            .map_err(failed)
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    use super::{CertificateDer, TrustError};

    pub fn is_trusted(_: &CertificateDer<'_>) -> bool {
        false
    }

    pub fn trust(_: &CertificateDer<'_>) -> Result<(), TrustError> {
        Err(TrustError("trusting a certificate needs macOS".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ca::CertificateAuthority, secrets::InMemory};

    // Only what reads: trusting would change the keychain of whoever runs the tests.
    #[test]
    fn a_new_certificate_is_not_trusted_yet() {
        let authority = CertificateAuthority::load_or_create(&InMemory::default()).unwrap();

        assert!(!is_trusted(authority.certificate_pem()));
    }

    #[test]
    fn what_is_not_a_certificate_is_not_taken() {
        assert!(!is_trusted("not a certificate"));
        assert!(trust("not a certificate").is_err());
    }
}
