//! The proxy of macOS, changed with `networksetup` and always given back as it was.
//!
//! Only the network service in use is changed. The iOS simulator needs it: it has no proxy of
//! its own and uses the one of the Mac.

use std::{io, process::Command};

use crate::undo::UndoCommand;

const NETWORKSETUP: &str = "/usr/sbin/networksetup";
const HOST: &str = "127.0.0.1";
/// The two manual proxies, by the names `networksetup` gives them.
const KINDS: [&str; 2] = ["webproxy", "securewebproxy"];

#[derive(Debug, thiserror::Error)]
pub enum SystemProxyError {
    #[error("could not read or change the network settings: {0}")]
    Run(#[from] io::Error),
    #[error("could not read or change the network settings: {0}")]
    Failed(String),
    #[error("no network service is in use")]
    NoService,
    /// Replacing a proxy would cut this Mac from what only it reaches, unless Mockeca goes
    /// through it too.
    #[error(
        "{service} already uses a proxy ({kind}), so Mockeca leaves the settings as they are. A \
         proxy that asks for no user and password can be set in Mockeca as the company proxy"
    )]
    AlreadyProxied { service: String, kind: &'static str },
}

/// Runs the commands that show and change the network settings.
pub trait Network {
    fn networksetup(&self, args: &[&str]) -> Result<String, SystemProxyError>;

    /// The interface of the default route, such as `en0`.
    fn default_interface(&self) -> Result<String, SystemProxyError>;
}

/// The network settings of this Mac.
pub struct MacNetwork;

impl Network for MacNetwork {
    fn networksetup(&self, args: &[&str]) -> Result<String, SystemProxyError> {
        run(NETWORKSETUP, args)
    }

    fn default_interface(&self) -> Result<String, SystemProxyError> {
        run("/sbin/route", &["-n", "get", "default"])?
            .lines()
            .find_map(|line| line.trim().strip_prefix("interface: "))
            .map(str::to_owned)
            .ok_or(SystemProxyError::NoService)
    }
}

fn run(program: &str, args: &[&str]) -> Result<String, SystemProxyError> {
    let output = Command::new(program).args(args).output()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    // `networksetup` reports some failures on the standard output.
    if output.status.success() && !text.contains("** Error") {
        return Ok(text);
    }
    let message = format!("{text}{}", String::from_utf8_lossy(&output.stderr));
    Err(SystemProxyError::Failed(message.trim().to_owned()))
}

/// What has to change for the Mac to use the proxy, and how to take it back.
pub struct Plan {
    pub service: String,
    port: u16,
    /// Commands that put back what is there now.
    pub undo: Vec<UndoCommand>,
    auto_discovery: bool,
}

impl Plan {
    /// Reads the settings of the service in use. Nothing is changed. `company` says that
    /// Mockeca goes through a company proxy, so that the one in use may be replaced.
    pub fn for_port(
        network: &impl Network,
        port: u16,
        company: bool,
    ) -> Result<Self, SystemProxyError> {
        let service = service_in_use(network)?;
        let already = |kind| SystemProxyError::AlreadyProxied {
            service: service.clone(),
            kind,
        };

        let automatic = network.networksetup(&["-getautoproxyurl", &service])?;
        if field(&automatic, "Enabled") == "Yes" {
            return Err(already("automatic configuration"));
        }

        let mut undo = Vec::new();
        for kind in KINDS {
            let settings = network.networksetup(&[&format!("-get{kind}"), &service])?;
            let (server, its_port) = (field(&settings, "Server"), field(&settings, "Port"));
            let enabled = field(&settings, "Enabled") == "Yes";
            // Ours still on was left by a run that did not end well: it goes back off.
            let ours = server == HOST && its_port == port.to_string();
            let theirs = enabled && !ours;
            // A user and password could not be put back.
            if theirs && (!company || field(&settings, "Authenticated Proxy Enabled") == "1") {
                return Err(already("manual proxy"));
            }
            if !server.is_empty() {
                // Setting the address turns the proxy on, so it is turned off afterwards.
                undo.push(command(&[
                    &format!("-set{kind}"),
                    &service,
                    server,
                    its_port,
                ]));
            }
            if !theirs {
                undo.push(command(&[&format!("-set{kind}state"), &service, "off"]));
            }
        }

        let discovery = network.networksetup(&["-getproxyautodiscovery", &service])?;
        let auto_discovery = discovery.trim().ends_with("On");
        if auto_discovery {
            undo.push(command(&["-setproxyautodiscovery", &service, "on"]));
        }

        Ok(Self {
            service,
            port,
            undo,
            auto_discovery,
        })
    }

    /// Points the Mac at the proxy. Keep [`Plan::undo`] before calling it.
    pub fn apply(&self, network: &impl Network) -> Result<(), SystemProxyError> {
        let port = self.port.to_string();
        for kind in KINDS {
            network.networksetup(&[&format!("-set{kind}"), &self.service, HOST, &port])?;
        }
        if self.auto_discovery {
            network.networksetup(&["-setproxyautodiscovery", &self.service, "off"])?;
        }
        Ok(())
    }
}

/// The name of the network service of the default route.
fn service_in_use(network: &impl Network) -> Result<String, SystemProxyError> {
    let interface = network.default_interface()?;
    let order = network.networksetup(&["-listnetworkserviceorder"])?;
    let device = format!("Device: {interface})");

    // Each service takes two lines: "(1) Wi-Fi" and "(Hardware Port: Wi-Fi, Device: en0)".
    let lines: Vec<&str> = order.lines().collect();
    lines
        .windows(2)
        .find(|pair| pair[1].ends_with(&device))
        .and_then(|pair| pair[0].split_once(") "))
        .map(|(_, service)| service.to_owned())
        .ok_or(SystemProxyError::NoService)
}

/// The value of `name` in the `name: value` lines that `networksetup` prints.
fn field<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        .map_or("", str::trim)
}

fn command(args: &[&str]) -> UndoCommand {
    UndoCommand {
        program: NETWORKSETUP.to_owned(),
        args: args.iter().map(|&arg| arg.to_owned()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A Mac with Wi-Fi in use, whose settings the tests choose.
    struct Fake {
        web: &'static str,
        automatic: &'static str,
        discovery: &'static str,
        changes: RefCell<Vec<String>>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                web: "Enabled: No\nServer: \nPort: 0\n",
                automatic: "URL: (null)\nEnabled: No\n",
                discovery: "Auto Proxy Discovery: Off\n",
                changes: RefCell::default(),
            }
        }
    }

    impl Network for Fake {
        fn networksetup(&self, args: &[&str]) -> Result<String, SystemProxyError> {
            let answer = match args[0] {
                "-listnetworkserviceorder" => {
                    "An asterisk (*) denotes that a network service is disabled.\n\
                     (1) USB LAN\n(Hardware Port: USB LAN, Device: en8)\n\n\
                     (2) Wi-Fi\n(Hardware Port: Wi-Fi, Device: en0)\n"
                }
                "-getautoproxyurl" => self.automatic,
                "-getwebproxy" | "-getsecurewebproxy" => self.web,
                "-getproxyautodiscovery" => self.discovery,
                _ => {
                    self.changes.borrow_mut().push(args.join(" "));
                    ""
                }
            };
            Ok(answer.to_owned())
        }

        fn default_interface(&self) -> Result<String, SystemProxyError> {
            Ok("en0".to_owned())
        }
    }

    fn undo(plan: &Plan) -> Vec<String> {
        plan.undo.iter().map(|c| c.args.join(" ")).collect()
    }

    #[test]
    fn only_the_service_in_use_is_changed() {
        let mac = Fake::default();

        let plan = Plan::for_port(&mac, 9090, false).unwrap();
        assert!(mac.changes.borrow().is_empty(), "planning changes nothing");
        plan.apply(&mac).unwrap();

        assert_eq!(
            *mac.changes.borrow(),
            [
                "-setwebproxy Wi-Fi 127.0.0.1 9090",
                "-setsecurewebproxy Wi-Fi 127.0.0.1 9090"
            ]
        );
        assert_eq!(
            undo(&plan),
            [
                "-setwebproxystate Wi-Fi off",
                "-setsecurewebproxystate Wi-Fi off"
            ]
        );
    }

    #[test]
    fn an_address_left_turned_off_is_put_back_turned_off() {
        let mac = Fake {
            web: "Enabled: No\nServer: proxy.example\nPort: 3128\n",
            ..Fake::default()
        };

        let plan = Plan::for_port(&mac, 9090, false).unwrap();

        assert_eq!(
            undo(&plan)[..2],
            [
                "-setwebproxy Wi-Fi proxy.example 3128",
                "-setwebproxystate Wi-Fi off"
            ]
        );
    }

    #[test]
    fn a_proxy_in_use_is_left_alone() {
        let manual = Fake {
            web: "Enabled: Yes\nServer: proxy.example\nPort: 3128\n",
            ..Fake::default()
        };
        let automatic = Fake {
            automatic: "URL: http://proxy.example/proxy.pac\nEnabled: Yes\n",
            ..Fake::default()
        };

        for mac in [manual, automatic] {
            assert!(matches!(
                Plan::for_port(&mac, 9090, false),
                Err(SystemProxyError::AlreadyProxied { .. })
            ));
        }
    }

    #[test]
    fn behind_a_company_proxy_the_one_in_use_is_replaced_and_put_back() {
        let mac = Fake {
            web: "Enabled: Yes\nServer: proxy.example\nPort: 3128\nAuthenticated Proxy Enabled: 0\n",
            ..Fake::default()
        };

        let plan = Plan::for_port(&mac, 9090, true).unwrap();

        assert_eq!(
            undo(&plan),
            [
                "-setwebproxy Wi-Fi proxy.example 3128",
                "-setsecurewebproxy Wi-Fi proxy.example 3128"
            ]
        );
    }

    #[test]
    fn a_proxy_with_a_password_and_one_set_by_a_file_are_never_replaced() {
        let password = Fake {
            web: "Enabled: Yes\nServer: proxy.example\nPort: 3128\nAuthenticated Proxy Enabled: 1\n",
            ..Fake::default()
        };
        let automatic = Fake {
            automatic: "URL: http://proxy.example/proxy.pac\nEnabled: Yes\n",
            ..Fake::default()
        };

        for mac in [password, automatic] {
            assert!(matches!(
                Plan::for_port(&mac, 9090, true),
                Err(SystemProxyError::AlreadyProxied { .. })
            ));
        }
    }

    #[test]
    fn a_proxy_of_our_own_left_on_goes_back_off() {
        let mac = Fake {
            web: "Enabled: Yes\nServer: 127.0.0.1\nPort: 9090\n",
            ..Fake::default()
        };

        let plan = Plan::for_port(&mac, 9090, false).unwrap();

        assert_eq!(undo(&plan)[1], "-setwebproxystate Wi-Fi off");
    }

    #[test]
    fn auto_discovery_is_turned_off_and_back_on() {
        let mac = Fake {
            discovery: "Auto Proxy Discovery: On\n",
            ..Fake::default()
        };

        let plan = Plan::for_port(&mac, 9090, false).unwrap();
        plan.apply(&mac).unwrap();

        assert_eq!(
            mac.changes.borrow().last().unwrap(),
            "-setproxyautodiscovery Wi-Fi off"
        );
        assert_eq!(
            undo(&plan).last().unwrap(),
            "-setproxyautodiscovery Wi-Fi on"
        );
    }
}
