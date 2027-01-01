//! Where this Mac is on the local network, for a device to reach the proxy.

use std::{
    io,
    net::{IpAddr, Ipv4Addr},
    process::Command,
};

/// The local network of this Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalNetwork {
    /// The address of this Mac, which devices are told to use.
    pub address: IpAddr,
    /// The hardware address of the router, which tells this network from another. Empty when
    /// it cannot be told.
    pub router: String,
}

/// Runs the commands of the system that say where the Mac is.
pub trait Commands {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<String>;
}

pub struct System;

impl Commands for System {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<String> {
        let output = Command::new(program).args(args).output()?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(io::Error::other(format!("{program} failed")))
        }
    }
}

/// The network of the default route, or else of the built-in interfaces, which a VPN can leave
/// aside. Only a private address counts: the proxy is never opened to a public one.
pub fn current(commands: &impl Commands) -> Option<LocalNetwork> {
    let route = commands.run("/sbin/route", &["-n", "get", "default"]);
    let default = route.ok().and_then(|text| field(&text, "interface:"));
    let interfaces = default
        .into_iter()
        .chain(["en0".to_owned(), "en1".to_owned()]);

    for interface in interfaces {
        let Ok(text) = commands.run("/usr/sbin/ipconfig", &["getifaddr", &interface]) else {
            continue;
        };
        let Some(address) = text
            .trim()
            .parse::<Ipv4Addr>()
            .ok()
            .filter(Ipv4Addr::is_private)
        else {
            continue;
        };
        return Some(LocalNetwork {
            address: address.into(),
            router: router(commands, &interface).unwrap_or_default(),
        });
    }
    None
}

fn router(commands: &impl Commands, interface: &str) -> Option<String> {
    let args = ["-n", "get", "-ifscope", interface, "default"];
    let gateway = field(&commands.run("/sbin/route", &args).ok()?, "gateway:")?;
    // "? (192.168.0.1) at aa:bb:cc:dd:ee:ff on en0 ifscope [ethernet]"
    let table = commands.run("/usr/sbin/arp", &["-n", &gateway]).ok()?;
    let hardware = table.split_once(" at ")?.1.split_whitespace().next()?;
    hardware.contains(':').then(|| hardware.to_owned())
}

/// The value of `name` in the lines that `route` prints.
fn field(text: &str, name: &str) -> Option<String> {
    let value = text
        .lines()
        .find_map(|line| line.trim().strip_prefix(name))?;
    Some(value.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Mac whose commands say what the test chooses.
    struct Fake(Vec<(&'static str, &'static str)>);

    impl Commands for Fake {
        fn run(&self, program: &str, args: &[&str]) -> io::Result<String> {
            let line = format!("{} {}", program.rsplit('/').next().unwrap(), args.join(" "));
            let found = self.0.iter().find(|(command, _)| *command == line);
            found
                .map(|(_, output)| (*output).to_owned())
                .ok_or_else(|| io::Error::other(line))
        }
    }

    const ROUTE: &str = "   route to: default\n  gateway: 192.168.0.1\n  interface: en0\n";
    const ARP: &str = "? (192.168.0.1) at aa:bb:cc:dd:ee:ff on en0 ifscope [ethernet]\n";

    #[test]
    fn the_address_and_the_router_of_the_default_route() {
        let mac = Fake(vec![
            ("route -n get default", ROUTE),
            ("ipconfig getifaddr en0", "192.168.0.14\n"),
            ("route -n get -ifscope en0 default", ROUTE),
            ("arp -n 192.168.0.1", ARP),
        ]);

        let network = current(&mac).unwrap();

        assert_eq!(network.address, IpAddr::from([192, 168, 0, 14]));
        assert_eq!(network.router, "aa:bb:cc:dd:ee:ff");
    }

    #[test]
    fn a_vpn_is_passed_over_and_a_public_address_never_used() {
        let behind_a_vpn = Fake(vec![
            ("route -n get default", "  interface: utun4\n"),
            ("ipconfig getifaddr en0", "203.0.113.9\n"),
            ("ipconfig getifaddr en1", "10.0.0.7\n"),
            ("arp -n 10.0.0.1", "10.0.0.1 (10.0.0.1) -- no entry\n"),
        ]);

        let network = current(&behind_a_vpn).unwrap();

        assert_eq!(network.address, IpAddr::from([10, 0, 0, 7]));
        assert_eq!(network.router, "");
        assert_eq!(current(&Fake(Vec::new())), None);
    }
}
