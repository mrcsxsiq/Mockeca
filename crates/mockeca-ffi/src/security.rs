//! What the Security tab of the Settings asks for: the certificate, the names that are hidden
//! and who may use the proxy.

use mockeca_core::mask::DEFAULT_NAMES;

use crate::{Engine, EngineError, failed, lock};

/// A name whose value is hidden when saving, copying and exporting.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HiddenName {
    pub name: String,
    /// Always hidden: it cannot be taken off.
    pub built_in: bool,
}

#[uniffi::export]
impl Engine {
    /// The names hidden in every project, then those of the open one.
    pub fn hidden_names(&self) -> Vec<HiddenName> {
        let built_in = DEFAULT_NAMES.into_iter().map(|name| HiddenName {
            name: name.to_owned(),
            built_in: true,
        });
        let project = lock(&self.proxy)
            .as_ref()
            .and_then(|proxy| proxy.open_project().ok());
        let added = project.into_iter().flat_map(|(project, _)| {
            let names = project.settings.mask.into_iter();
            names.map(|name| HiddenName {
                name,
                built_in: false,
            })
        });
        built_in.chain(added).collect()
    }

    /// Hides a name in the open project, or stops to, and writes it.
    pub fn set_name_hidden(&self, name: &str, hidden: bool) -> Result<(), EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let changed = proxy.change_project(|project| {
            project.set_hidden(name, hidden);
            Ok(())
        });
        changed.map_err(failed)
    }

    /// Asks the user about each new device of the network, or allows them all.
    pub fn set_only_approved(&self, only_approved: bool) {
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_only_approved(only_approved);
        }
    }

    /// The certificate devices install, as PEM. It holds no key.
    pub fn certificate_pem(&self) -> Option<String> {
        lock(&self.proxy)
            .as_ref()
            .map(|proxy| proxy.certificate_pem())
    }

    /// Makes another certificate authority, in place of the one in the Keychain. Devices that
    /// trust the old one have to be connected again.
    pub fn new_certificate(&self) -> Result<(), EngineError> {
        // Before anything is locked: macOS may ask the user about the Keychain.
        let authority = another_authority()?;
        let certificate = authority.certificate_pem().to_owned();
        if let Some(proxy) = lock(&self.proxy).as_ref() {
            proxy.set_authority(authority);
        }
        if let Some(devices) = lock(&self.devices).as_mut() {
            devices.set_certificate(certificate);
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn another_authority() -> Result<mockeca_core::ca::CertificateAuthority, EngineError> {
    let keychain = mockeca_core::secrets::Keychain::certificate_authority();
    mockeca_core::ca::CertificateAuthority::replace(&keychain).map_err(failed)
}

#[cfg(not(target_os = "macos"))]
fn another_authority() -> Result<mockeca_core::ca::CertificateAuthority, EngineError> {
    Err(failed("the certificate authority needs macOS"))
}
