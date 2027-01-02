//! What a device has of its own: a scenario, a network and how much of it is read.

use std::{collections::HashMap, net::IpAddr};

/// A device as the proxy tells it apart: one of the network by its address, one of this Mac by
/// the port its requests arrive at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceId {
    Network(IpAddr),
    Local(u16),
}

impl DeviceId {
    fn canonical(self) -> Self {
        match self {
            Self::Network(address) => Self::Network(address.to_canonical()),
            local @ Self::Local(_) => local,
        }
    }
}

/// How the network of a device behaves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NetworkProfile {
    #[default]
    Normal,
    FourG,
    ThreeG,
    /// Slow, and one request in five is lost.
    Unstable,
    /// No internet: every connection is dropped.
    Offline,
}

/// Of this many requests on an unstable network, the last is lost.
const LOST_EVERY: u64 = 5;

impl NetworkProfile {
    /// Added before each answer.
    pub(super) fn delay_ms(self) -> u64 {
        match self {
            Self::Normal | Self::Offline => 0,
            Self::FourG => 60,
            Self::ThreeG => 300,
            Self::Unstable => 500,
        }
    }

    /// How fast an answer arrives, when the network sets a limit.
    pub(super) fn bytes_per_second(self) -> Option<u64> {
        match self {
            Self::FourG => Some(9_000_000 / 8),
            Self::ThreeG => Some(1_500_000 / 8),
            Self::Normal | Self::Unstable | Self::Offline => None,
        }
    }
}

/// What the user chose for one device. It holds while Mockeca runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSettings {
    /// A scenario of its own, which wins over the active one.
    pub scenario: Option<String>,
    pub network: NetworkProfile,
    /// Off, its traffic goes through unseen, as when the capture is paused.
    pub captured: bool,
    /// Hosts that are not listed pass through without being shown.
    pub only_listed_hosts: bool,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            scenario: None,
            network: NetworkProfile::Normal,
            captured: true,
            only_listed_hosts: false,
        }
    }
}

/// The devices that have something of their own.
#[derive(Default)]
pub(super) struct Profiles {
    chosen: HashMap<DeviceId, DeviceSettings>,
    /// The requests each one sent on an unstable network.
    sent: HashMap<DeviceId, u64>,
}

impl Profiles {
    pub fn settings(&self, device: DeviceId) -> DeviceSettings {
        let chosen = self.chosen.get(&device.canonical());
        chosen.cloned().unwrap_or_default()
    }

    pub fn set(&mut self, device: DeviceId, settings: DeviceSettings) {
        let device = device.canonical();
        if settings.network != self.settings(device).network {
            self.sent.remove(&device);
        }
        self.chosen.insert(device, settings);
    }

    /// Whether the request a device sends now is lost on its network.
    pub fn lose(&mut self, device: DeviceId) -> bool {
        let device = device.canonical();
        match self.settings(device).network {
            NetworkProfile::Offline => true,
            NetworkProfile::Unstable => {
                let sent = self.sent.entry(device).or_default();
                *sent += 1;
                sent.is_multiple_of(LOST_EVERY)
            }
            NetworkProfile::Normal | NetworkProfile::FourG | NetworkProfile::ThreeG => false,
        }
    }

    /// The scenarios the devices have on.
    pub fn scenarios(&mut self) -> impl Iterator<Item = &mut Option<String>> {
        self.chosen
            .values_mut()
            .map(|settings| &mut settings.scenario)
    }
}
