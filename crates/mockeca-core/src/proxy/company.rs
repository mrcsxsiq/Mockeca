//! The proxy of a company, which Mockeca goes through when the network only reaches the
//! internet that way. Only a proxy that asks for no user and password.

use std::{
    io,
    net::IpAddr,
    str::FromStr,
    sync::{Arc, PoisonError, RwLock},
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

/// The most a proxy may say before its tunnel is open.
const ANSWER_LIMIT: usize = 8 * 1024;

/// Where the company proxy listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanyProxy {
    host: String,
    port: u16,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("write the company proxy as host:port, without a user and password")]
pub struct BadAddress;

impl FromStr for CompanyProxy {
    type Err = BadAddress;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let text = text.strip_prefix("http://").unwrap_or(text);
        let text = text.strip_suffix('/').unwrap_or(text);
        if text.contains(['@', '/', ' ']) {
            return Err(BadAddress);
        }
        let (host, port) = text.rsplit_once(':').ok_or(BadAddress)?;
        // An IPv6 address needs its brackets, or its last part would pass for the port.
        let bracketed = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'));
        let host = match bracketed {
            Some(host) => host,
            None if host.contains(':') => return Err(BadAddress),
            None => host,
        };
        let port = port.parse().ok().filter(|&port| port != 0);
        match port {
            Some(port) if !host.is_empty() => Ok(Self {
                host: host.to_owned(),
                port,
            }),
            _ => Err(BadAddress),
        }
    }
}

impl CompanyProxy {
    /// A connection to the proxy itself, for a request it is sent whole.
    pub(crate) async fn reach(&self) -> io::Result<TcpStream> {
        TcpStream::connect((self.host.as_str(), self.port)).await
    }

    /// A connection the proxy carries to `host` and `port`. The proxy finds the name.
    pub(crate) async fn tunnel(&self, host: &str, port: u16) -> io::Result<TcpStream> {
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let target = match host.contains(':') {
            true => format!("[{host}]:{port}"),
            false => format!("{host}:{port}"),
        };
        let mut stream = self.reach().await?;
        let request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n");
        stream.write_all(request.as_bytes()).await?;
        // Byte by byte, to take nothing of what the server says after it.
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n\r\n") {
            if answer.len() == ANSWER_LIMIT {
                return Err(io::Error::other("the company proxy answered too much"));
            }
            answer.push(stream.read_u8().await?);
        }
        match status(&answer) {
            Some(200..=299) => Ok(stream),
            Some(407) => Err(io::Error::other(
                "the company proxy asks for a user and password, which Mockeca cannot give yet",
            )),
            Some(status) => Err(io::Error::other(format!(
                "the company proxy answered {status}"
            ))),
            None => Err(io::Error::other(
                "the company proxy did not answer as a proxy",
            )),
        }
    }
}

fn status(answer: &[u8]) -> Option<u16> {
    let line = answer.split(|&byte| byte == b'\r').next()?;
    let mut parts = std::str::from_utf8(line).ok()?.split(' ');
    parts.next()?.starts_with("HTTP/").then_some(())?;
    parts.next()?.parse().ok()
}

/// Whether `host` is reached without the company proxy: what is on this Mac or on this network
/// is not for it to find.
fn is_near(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(address) = host.parse::<IpAddr>() {
        return match address {
            IpAddr::V4(address) => {
                address.is_loopback() || address.is_private() || address.is_link_local()
            }
            IpAddr::V6(address) => {
                address.is_loopback()
                    || address.is_unique_local()
                    || address.is_unicast_link_local()
            }
        };
    }
    let host = host.to_ascii_lowercase();
    // A name with no dot, such as `localhost` or that of a server of the office.
    !host.contains('.') || host.ends_with(".local") || host.ends_with(".localhost")
}

/// The setting, shared by every part of the engine that opens a connection.
#[derive(Debug, Clone, Default)]
pub(crate) struct Route(Arc<RwLock<Option<CompanyProxy>>>);

impl Route {
    pub(crate) fn set(&self, proxy: Option<CompanyProxy>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = proxy;
    }

    /// The proxy to go through to reach `host`, if any.
    pub(crate) fn to(&self, host: &str) -> Option<CompanyProxy> {
        let proxy = self.0.read().unwrap_or_else(PoisonError::into_inner);
        proxy.clone().filter(|_| !is_near(host))
    }
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;

    use super::*;

    fn parsed(text: &str) -> Option<(String, u16)> {
        let proxy = text.parse::<CompanyProxy>().ok()?;
        Some((proxy.host, proxy.port))
    }

    #[test]
    fn the_address_is_a_host_and_a_port() {
        let company = Some(("proxy.company.example".to_owned(), 8080));
        assert_eq!(parsed("proxy.company.example:8080"), company);
        assert_eq!(parsed(" http://proxy.company.example:8080/ "), company);
        assert_eq!(parsed("10.1.2.3:3128"), Some(("10.1.2.3".to_owned(), 3128)));
        assert_eq!(parsed("[fd00::1]:80"), Some(("fd00::1".to_owned(), 80)));

        for wrong in [
            "",
            "proxy.company.example",
            "proxy.company.example:0",
            "proxy.company.example:http",
            ":8080",
            "fd00::1",
            "user:secret@proxy.company.example:8080",
            "https://proxy.company.example:8080",
        ] {
            assert_eq!(parsed(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn what_is_on_this_network_is_reached_directly() {
        let route = Route::default();
        route.set("proxy.company.example:8080".parse().ok());

        for near in [
            "localhost",
            "127.0.0.1",
            "10.0.2.2",
            "192.168.1.20",
            "172.16.0.4",
            "169.254.1.1",
            "::1",
            "[fe80::1]",
            "fd00::7",
            "printer.local",
            "app.localhost",
            "buildserver",
        ] {
            assert_eq!(route.to(near), None, "{near}");
        }
        for far in ["api.shop.example", "93.184.215.14", "2606:4700::1111"] {
            assert!(route.to(far).is_some(), "{far}");
        }
    }

    #[test]
    fn with_none_set_everything_is_reached_directly() {
        assert_eq!(Route::default().to("api.shop.example"), None);
    }

    /// A proxy that reads the request and answers `answer`.
    async fn answering(answer: &'static str) -> CompanyProxy {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            let _ = socket.read(&mut request).await.unwrap();
            socket.write_all(answer.as_bytes()).await.unwrap();
        });
        address.to_string().parse().unwrap()
    }

    #[tokio::test]
    async fn a_refused_tunnel_says_why() {
        for (answer, said) in [
            (
                "HTTP/1.1 407 Proxy Authentication Required\r\n\r\n",
                "user and password",
            ),
            ("HTTP/1.1 403 Forbidden\r\n\r\n", "answered 403"),
            ("220 mail ready\r\n\r\n", "did not answer as a proxy"),
        ] {
            let proxy = answering(answer).await;

            let error = proxy.tunnel("api.shop.example", 443).await.unwrap_err();

            assert!(error.to_string().contains(said), "{error}");
        }
    }

    #[tokio::test]
    async fn the_bytes_after_the_answer_stay_for_the_server() {
        let proxy = answering("HTTP/1.1 200 Connection established\r\n\r\nhello").await;

        let mut stream = proxy.tunnel("api.shop.example", 443).await.unwrap();
        let mut said = [0; 5];
        stream.read_exact(&mut said).await.unwrap();

        assert_eq!(&said, b"hello");
    }
}
