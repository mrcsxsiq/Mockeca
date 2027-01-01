//! The devices of the local network, for the app.

use std::{
    io,
    net::{IpAddr, SocketAddr},
    sync::atomic::Ordering,
};

use mockeca_core::{lan, proxy::RunningProxy};

use crate::{Engine, EngineError, failed, lock};

/// Where devices of the local network reach the proxy.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NetworkAddress {
    pub host: String,
    pub port: u16,
}

impl From<SocketAddr> for NetworkAddress {
    fn from(address: SocketAddr) -> Self {
        Self {
            host: address.ip().to_string(),
            port: address.port(),
        }
    }
}

/// A device of this network the user decided about.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceInfo {
    pub address: String,
    pub name: String,
    pub allowed: bool,
}

#[uniffi::export]
impl Engine {
    /// Says whether a device is being connected. The proxy is open to the local network then,
    /// and while a device of this network is allowed. Returns where devices reach it.
    pub fn set_connecting_device(
        &self,
        connecting: bool,
    ) -> Result<Option<NetworkAddress>, EngineError> {
        self.connecting_device.store(connecting, Ordering::Relaxed);
        self.follow_network()
    }

    /// Opens or closes the proxy again, for the network the Mac is on now.
    pub fn follow_network(&self) -> Result<Option<NetworkAddress>, EngineError> {
        let network = lan::current(&lan::System);
        let connecting = self.connecting_device.load(Ordering::Relaxed);
        let mut proxy = lock(&self.proxy);
        let proxy = proxy
            .as_mut()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let address = self
            .runtime
            .block_on(proxy.follow_network(connecting, network.as_ref()))
            .map_err(failed)?;
        Ok(address.map(NetworkAddress::from))
    }

    /// Lets a device that tried to use the proxy do so, or not.
    pub fn decide_device(&self, address: &str, allowed: bool) -> Result<(), EngineError> {
        let address: IpAddr = address.parse().map_err(failed)?;
        let decided = self.with_proxy(|proxy| proxy.decide_device(address, allowed))?;
        if !decided {
            return Err(failed("that device is no longer waiting"));
        }
        // The port stays open for one that is allowed, and closes with none.
        self.follow_network()?;
        Ok(())
    }

    /// Drops what was said about a device, which is asked about again.
    pub fn forget_device(&self, address: &str) -> Result<(), EngineError> {
        let address: IpAddr = address.parse().map_err(failed)?;
        self.with_proxy(|proxy| proxy.forget_device(address))?;
        self.follow_network()?;
        Ok(())
    }

    /// The devices of this network the user decided about.
    pub fn known_devices(&self) -> Vec<DeviceInfo> {
        let proxy = lock(&self.proxy);
        let devices = proxy.as_ref().map(|proxy| proxy.known_devices());
        devices
            .unwrap_or_default()
            .into_iter()
            .map(|device| DeviceInfo {
                address: device.address.to_string(),
                name: device.name,
                allowed: device.allowed,
            })
            .collect()
    }
}

impl Engine {
    /// Runs on the proxy and lets go of it, so that the network can be followed after.
    fn with_proxy<T>(
        &self,
        work: impl FnOnce(&RunningProxy) -> io::Result<T>,
    ) -> Result<T, EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        work(proxy).map_err(failed)
    }
}
