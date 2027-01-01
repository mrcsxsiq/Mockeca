//! Where secrets are kept. The private key of the certificate authority only ever goes here.

/// A place that keeps one secret.
pub trait SecretStore {
    /// The stored secret, or `None` when there is none yet.
    fn read(&self) -> Result<Option<Vec<u8>>, SecretError>;

    /// Keeps `secret`, replacing what was there.
    fn write(&self, secret: &[u8]) -> Result<(), SecretError>;
}

/// The store could not be read or written. The message never contains the secret.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SecretError(pub String);

#[cfg(target_os = "macos")]
pub use keychain::Keychain;

#[cfg(target_os = "macos")]
mod keychain {
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    use super::{SecretError, SecretStore};

    /// `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;

    /// An item of the user's Keychain.
    pub struct Keychain {
        service: String,
        account: String,
    }

    impl Keychain {
        pub fn new(service: impl Into<String>, account: impl Into<String>) -> Self {
            Self {
                service: service.into(),
                account: account.into(),
            }
        }

        /// The item that holds the certificate authority of this Mac.
        pub fn certificate_authority() -> Self {
            Self::new("app.mockeca", "certificate-authority")
        }

        /// Removes the item. Removing one that is not there is not an error.
        pub fn delete(&self) -> Result<(), SecretError> {
            match delete_generic_password(&self.service, &self.account) {
                Err(error) if error.code() != NOT_FOUND => Err(failed("delete", &error)),
                _ => Ok(()),
            }
        }
    }

    impl SecretStore for Keychain {
        fn read(&self) -> Result<Option<Vec<u8>>, SecretError> {
            match get_generic_password(&self.service, &self.account) {
                Ok(secret) => Ok(Some(secret)),
                Err(error) if error.code() == NOT_FOUND => Ok(None),
                Err(error) => Err(failed("read", &error)),
            }
        }

        fn write(&self, secret: &[u8]) -> Result<(), SecretError> {
            set_generic_password(&self.service, &self.account, secret)
                .map_err(|error| failed("write", &error))
        }
    }

    fn failed(action: &str, error: &security_framework::base::Error) -> SecretError {
        SecretError(format!("could not {action} the Keychain item: {error}"))
    }
}
