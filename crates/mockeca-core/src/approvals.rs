//! The devices of the network that asked to use the proxy, and what the user said about each.
//!
//! A device is known by its address on one network, which the hardware address of the router
//! tells apart from another that hands out the same addresses.

use std::{
    fs, io,
    net::IpAddr,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// How many devices can be waiting for an answer, so that a scan of the network adds no more.
const WAITING: usize = 20;

/// The name of a device that says nothing of itself.
const UNNAMED: &str = "Device";

/// A device the user decided about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDevice {
    pub address: IpAddr,
    /// What it says it is, such as "iPhone, iOS 26".
    pub name: String,
    /// The router of the network it is on. Empty when that could not be told.
    pub network: String,
    pub allowed: bool,
}

/// What to do with a request of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    Refused,
    /// Refused, and the user must be asked about it, or told a better name for it.
    Ask(String),
    /// Allowed because every device is, and written down under this name.
    Joined(String),
}

/// What is known of the devices. Only what was decided is written.
#[derive(Default)]
pub struct Approvals {
    file: Option<PathBuf>,
    /// The router of the network this Mac is on.
    network: String,
    decided: Vec<KnownDevice>,
    waiting: Vec<(IpAddr, String)>,
    /// Whether a device that was not decided about is allowed without asking.
    open: bool,
}

impl Approvals {
    /// Reads what was decided before. A file that cannot be read asks about every device again.
    pub fn load(file: &Path) -> Self {
        let decided = fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file: Some(file.to_owned()),
            decided,
            ..Self::default()
        }
    }

    /// Moves to the network of a router. Who was waiting on another one is gone.
    pub fn on_network(&mut self, router: &str) {
        if self.network != router {
            router.clone_into(&mut self.network);
            self.waiting.clear();
        }
    }

    /// Allows every device that was not decided about, or asks the user about each. One the
    /// user refused stays refused.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    /// Says whether a request of the device at `address` may go on. `agent` is its
    /// `User-Agent`.
    pub fn admit(&mut self, address: IpAddr, agent: Option<&str>) -> Verdict {
        if let Some(device) = self.here().find(|device| device.address == address) {
            return if device.allowed {
                Verdict::Allowed
            } else {
                Verdict::Refused
            };
        }

        let name = name_of(agent);
        if self.open {
            self.waiting.retain(|(other, _)| *other != address);
            let network = self.network.clone();
            self.decided.push(KnownDevice {
                address,
                name: name.clone(),
                network,
                allowed: true,
            });
            // One that cannot be written is allowed for this run only.
            let _ = self.write();
            return Verdict::Joined(name);
        }
        if let Some((_, known)) = self.waiting.iter_mut().find(|(other, _)| *other == address) {
            // The first requests of a phone are often of the system, which says little.
            if specific(&name) > specific(known) {
                known.clone_from(&name);
                return Verdict::Ask(name);
            }
            return Verdict::Refused;
        }
        if self.waiting.len() >= WAITING {
            return Verdict::Refused;
        }
        self.waiting.push((address, name.clone()));
        Verdict::Ask(name)
    }

    /// Writes what the user says about a device that is waiting or was decided before.
    pub fn decide(&mut self, address: IpAddr, allowed: bool) -> io::Result<bool> {
        let waiting = self.waiting.iter().position(|(other, _)| *other == address);
        let name = match waiting {
            Some(place) => self.waiting.remove(place).1,
            None => match self.here().find(|device| device.address == address) {
                Some(device) => device.name.clone(),
                None => return Ok(false),
            },
        };
        let network = self.network.clone();
        self.decided
            .retain(|device| device.address != address || device.network != network);
        self.decided.push(KnownDevice {
            address,
            name,
            network,
            allowed,
        });
        self.write()?;
        Ok(true)
    }

    /// Gives a device that was decided about the name the user chose. `false` when there is no
    /// such device, or no name.
    pub fn rename(&mut self, address: IpAddr, name: &str) -> io::Result<bool> {
        let name = name.trim();
        let network = &self.network;
        let device = self
            .decided
            .iter_mut()
            .find(|device| device.address == address && device.network == *network);
        match device {
            Some(device) if !name.is_empty() => {
                name.clone_into(&mut device.name);
                self.write()?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Drops what was said about a device, which is asked about again.
    pub fn forget(&mut self, address: IpAddr) -> io::Result<bool> {
        let before = self.decided.len() + self.waiting.len();
        let network = self.network.clone();
        self.decided
            .retain(|device| device.address != address || device.network != network);
        self.waiting.retain(|(other, _)| *other != address);
        self.write()?;
        Ok(self.decided.len() + self.waiting.len() < before)
    }

    /// Those decided on this network.
    pub fn devices(&self) -> Vec<KnownDevice> {
        self.here().cloned().collect()
    }

    /// Whether a device of this network may use the proxy.
    pub fn any_allowed(&self) -> bool {
        self.here().any(|device| device.allowed)
    }

    fn here(&self) -> impl Iterator<Item = &KnownDevice> {
        self.decided
            .iter()
            .filter(|device| device.network == self.network)
    }

    /// A network that could not be told apart is not written: any other would look like it.
    fn write(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let kept: Vec<_> = self
            .decided
            .iter()
            .filter(|device| !device.network.is_empty() && !device.network.starts_with('?'))
            .collect();
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // Written aside and moved, so that a crash never leaves half a file.
        let aside = file.with_extension("tmp");
        fs::write(&aside, serde_json::to_vec_pretty(&kept)?)?;
        fs::rename(aside, file)
    }
}

/// What a `User-Agent` says the device is. iPhones do not say their model, and the browsers
/// of Android say neither the model nor the version.
fn name_of(agent: Option<&str>) -> String {
    let Some(agent) = agent else {
        return UNNAMED.to_owned();
    };
    for (device, system) in [("iPhone", "iOS"), ("iPad", "iPadOS")] {
        if agent.contains(device) {
            return match after(agent, "OS ") {
                Some(version) => format!("{device}, {system} {version}"),
                None => device.to_owned(),
            };
        }
    }
    if agent.contains("Android") {
        return match after(agent, "Android ") {
            // "Android 10; K" is what every browser says.
            Some(version) if !agent.contains("; K)") => format!("Android {version}"),
            _ => "Android device".to_owned(),
        };
    }
    if agent.contains("okhttp") {
        return "Android device".to_owned();
    }
    if agent.contains("CFNetwork") {
        return "Apple device".to_owned();
    }
    UNNAMED.to_owned()
}

/// The number that follows `mark`.
fn after<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    let rest = &text[text.find(mark)? + mark.len()..];
    let end = rest
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// How much a name tells.
fn specific(name: &str) -> u8 {
    match name {
        UNNAMED => 0,
        "Apple device" | "Android device" => 1,
        _ if name.contains(char::is_numeric) => 3,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X)";

    fn address(last: u8) -> IpAddr {
        IpAddr::from([192, 168, 0, last])
    }

    #[test]
    fn a_new_device_is_refused_until_the_user_allows_it() {
        let mut approvals = Approvals::default();

        assert_eq!(
            approvals.admit(address(52), None),
            Verdict::Ask("Device".to_owned())
        );
        assert_eq!(approvals.admit(address(52), None), Verdict::Refused);
        // The name gets better, once.
        assert_eq!(
            approvals.admit(address(52), Some(PHONE)),
            Verdict::Ask("iPhone, iOS 26".to_owned())
        );
        assert_eq!(approvals.admit(address(52), Some(PHONE)), Verdict::Refused);

        assert!(approvals.decide(address(52), true).unwrap());
        assert_eq!(approvals.admit(address(52), None), Verdict::Allowed);
        assert!(approvals.any_allowed());
        assert_eq!(approvals.devices()[0].name, "iPhone, iOS 26");

        assert!(approvals.decide(address(52), false).unwrap());
        assert_eq!(approvals.admit(address(52), None), Verdict::Refused);
        assert!(!approvals.any_allowed());

        assert!(approvals.forget(address(52)).unwrap());
        assert!(!approvals.forget(address(52)).unwrap());
        assert!(!approvals.decide(address(52), true).unwrap());
    }

    #[test]
    fn what_was_decided_is_kept_for_its_network_only() {
        let folder = std::env::temp_dir().join(format!("mockeca-approvals-{}", std::process::id()));
        let file = folder.join("devices.json");
        let _ = fs::remove_dir_all(&folder);

        let mut approvals = Approvals::load(&file);
        approvals.on_network("aa:bb:cc:dd:ee:ff");
        approvals.admit(address(52), Some(PHONE));
        approvals.decide(address(52), true).unwrap();
        approvals.admit(address(53), None);

        let mut again = Approvals::load(&file);
        again.on_network("aa:bb:cc:dd:ee:ff");
        assert_eq!(again.admit(address(52), None), Verdict::Allowed);
        assert_eq!(again.devices().len(), 1);

        // The same address on another network is another device.
        again.on_network("11:22:33:44:55:66");
        assert!(!again.any_allowed());
        assert!(matches!(again.admit(address(52), None), Verdict::Ask(_)));

        // With no router to tell it apart, nothing is written.
        again.on_network("?10.0.0.7");
        again.admit(address(60), None);
        again.decide(address(60), true).unwrap();
        let read = fs::read_to_string(&file).unwrap();
        assert!(!read.contains("192.168.0.60"), "{read}");

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_scan_of_the_network_asks_a_bounded_number_of_times() {
        let mut approvals = Approvals::default();
        let asked = (0..100)
            .filter(|&last| matches!(approvals.admit(address(last), None), Verdict::Ask(_)))
            .count();

        assert_eq!(asked, WAITING);
    }

    #[test]
    fn devices_are_named_by_what_they_say() {
        let named = |agent| name_of(Some(agent));

        assert_eq!(
            named("Mozilla/5.0 (iPad; CPU OS 18_2 like Mac OS X)"),
            "iPad, iPadOS 18"
        );
        assert_eq!(
            named("Dalvik/2.1.0 (Linux; U; Android 15; Pixel 8)"),
            "Android 15"
        );
        assert_eq!(
            named("Mozilla/5.0 (Linux; Android 10; K)"),
            "Android device"
        );
        assert_eq!(named("okhttp/4.12.0"), "Android device");
        assert_eq!(
            named("Market/3.2 CFNetwork/1568 Darwin/24.0.0"),
            "Apple device"
        );
        assert_eq!(named("curl/8.7.1"), "Device");
    }

    #[test]
    fn the_user_names_a_device() {
        let address = "192.0.2.7".parse().unwrap();
        let mut approvals = Approvals::default();
        approvals.on_network("router");
        assert!(!approvals.rename(address, "Test phone").unwrap());
        approvals.admit(address, Some("okhttp/4.12"));
        approvals.decide(address, true).unwrap();

        assert!(approvals.rename(address, "  Test phone ").unwrap());
        assert!(!approvals.rename(address, "  ").unwrap());

        assert_eq!(approvals.devices()[0].name, "Test phone");
    }

    #[test]
    fn with_every_device_allowed_a_new_one_joins_without_asking() {
        let mut approvals = Approvals::default();
        approvals.on_network("router");
        approvals.admit(address(7), None);
        approvals.decide(address(7), false).unwrap();
        approvals.admit(address(52), None);

        approvals.set_open(true);

        assert_eq!(
            approvals.admit(address(52), Some(PHONE)),
            Verdict::Joined("iPhone, iOS 26".to_owned())
        );
        assert_eq!(approvals.admit(address(52), None), Verdict::Allowed);
        // One the user refused stays so.
        assert_eq!(approvals.admit(address(7), None), Verdict::Refused);

        approvals.set_open(false);
        assert!(matches!(
            approvals.admit(address(60), None),
            Verdict::Ask(_)
        ));
    }
}
