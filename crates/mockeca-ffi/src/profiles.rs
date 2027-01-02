//! What each device has of its own, for the app.

use mockeca_core::proxy::{DeviceId, DeviceSettings, NetworkProfile};

use crate::{Engine, EngineError, failed, lock};

/// A device as the proxy tells it apart.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum DeviceKey {
    /// A device of the network, by its address.
    Network { address: String },
    /// A device of this Mac, by the port its requests arrive at.
    Local { port: u16 },
}

impl DeviceKey {
    fn id(&self) -> Option<DeviceId> {
        match self {
            Self::Network { address } => address.parse().ok().map(DeviceId::Network),
            Self::Local { port } => Some(DeviceId::Local(*port)),
        }
    }
}

/// [`NetworkProfile`] as the app sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DeviceNetwork {
    Normal,
    FourG,
    ThreeG,
    Unstable,
    Offline,
}

impl From<NetworkProfile> for DeviceNetwork {
    fn from(profile: NetworkProfile) -> Self {
        match profile {
            NetworkProfile::Normal => Self::Normal,
            NetworkProfile::FourG => Self::FourG,
            NetworkProfile::ThreeG => Self::ThreeG,
            NetworkProfile::Unstable => Self::Unstable,
            NetworkProfile::Offline => Self::Offline,
        }
    }
}

impl From<DeviceNetwork> for NetworkProfile {
    fn from(network: DeviceNetwork) -> Self {
        match network {
            DeviceNetwork::Normal => Self::Normal,
            DeviceNetwork::FourG => Self::FourG,
            DeviceNetwork::ThreeG => Self::ThreeG,
            DeviceNetwork::Unstable => Self::Unstable,
            DeviceNetwork::Offline => Self::Offline,
        }
    }
}

/// [`DeviceSettings`] as the app sees them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceOptions {
    /// A scenario of its own; none follows the project.
    pub scenario: Option<String>,
    pub network: DeviceNetwork,
    pub captured: bool,
    pub only_listed_hosts: bool,
}

impl From<DeviceSettings> for DeviceOptions {
    fn from(settings: DeviceSettings) -> Self {
        Self {
            scenario: settings.scenario,
            network: settings.network.into(),
            captured: settings.captured,
            only_listed_hosts: settings.only_listed_hosts,
        }
    }
}

impl From<DeviceOptions> for DeviceSettings {
    fn from(options: DeviceOptions) -> Self {
        Self {
            scenario: options.scenario,
            network: options.network.into(),
            captured: options.captured,
            only_listed_hosts: options.only_listed_hosts,
        }
    }
}

#[uniffi::export]
impl Engine {
    /// Sets what a device has of its own. `false` when it cannot be done.
    pub fn set_device(&self, key: &DeviceKey, options: DeviceOptions) -> bool {
        let proxy = lock(&self.proxy);
        match (proxy.as_ref(), key.id()) {
            (Some(proxy), Some(device)) => proxy.set_device(device, options.into()),
            _ => false,
        }
    }

    pub fn device_options(&self, key: &DeviceKey) -> DeviceOptions {
        let proxy = lock(&self.proxy);
        let settings = match (proxy.as_ref(), key.id()) {
            (Some(proxy), Some(device)) => proxy.device_settings(device),
            _ => DeviceSettings::default(),
        };
        settings.into()
    }

    /// Names a device of the network that the user decided about.
    pub fn rename_device(&self, address: &str, name: &str) -> Result<(), EngineError> {
        let address = address.parse().map_err(failed)?;
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let renamed = proxy.rename_device(address, name).map_err(failed)?;
        renamed
            .then_some(())
            .ok_or_else(|| failed("that device has no name to change"))
    }
}
