//! Who may use the proxy, and what it answers by itself, before a request is carried.

use std::{collections::HashSet, net::IpAddr};

use hudsucker::{
    Body,
    hyper::{Method, Response, StatusCode, Uri},
};
use tokio::net::lookup_host;

use super::{Event, Shared, setup};
use crate::approvals::Verdict;

/// A request, as far as it takes to say whether it goes on.
pub(super) struct Asked {
    /// The address the request came from.
    pub from: IpAddr,
    pub method: Method,
    pub uri: Uri,
    pub agent: Option<String>,
}

/// What the proxy says itself: to a device that may not use it, and to whoever asks for its
/// own address. `None` for a request to carry.
pub(super) async fn gate(shared: &Shared, asked: Asked) -> Option<Response<Body>> {
    let device = asked.from.to_canonical();
    let agent = asked.agent.as_deref();
    let own_address = shared.network_address();
    let remote = shared.is_device(device);
    let verdict = if remote {
        shared.approvals().admit(device, agent)
    } else {
        Verdict::Allowed
    };
    match &verdict {
        Verdict::Ask(name) => shared.send(Event::DeviceAsks {
            address: device,
            name: name.clone(),
        }),
        Verdict::Joined(name) => shared.send(Event::DeviceJoined {
            address: device,
            name: name.clone(),
        }),
        Verdict::Allowed | Verdict::Refused => {}
    }

    // The certificate is for whoever asks: a device installs it before it is allowed.
    if is_own(&asked.uri, own_address, &shared.ports()) {
        if asked.method == Method::CONNECT {
            return Some(refusal("This is the Mockeca proxy.\n"));
        }
        let agent = agent.unwrap_or_default();
        let certificate = shared.certificate_pem();
        return Some(setup::page(asked.uri.path(), agent, &certificate));
    }
    if !matches!(verdict, Verdict::Allowed | Verdict::Joined(_)) {
        return Some(refusal(
            "This device waits to be allowed in Mockeca, on the Mac.\n",
        ));
    }
    // What only this Mac can reach stays so.
    if remote && leads_here(&asked.uri).await {
        return Some(refusal(
            "Mockeca does not carry requests of a device to the Mac itself.\n",
        ));
    }
    None
}

fn refusal(text: &'static str) -> Response<Body> {
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = StatusCode::FORBIDDEN;
    response
}

/// Whether a request asks for the proxy itself: with no host, as a browser does that opens
/// its address, or with that address, as one that already uses it does.
fn is_own(uri: &Uri, network: Option<IpAddr>, ports: &HashSet<u16>) -> bool {
    let Some(host) = uri.host() else {
        return true;
    };
    let address = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
    let mine = address.is_some_and(|address| address.is_loopback() || network == Some(address));
    mine && ports.contains(&uri.port_u16().unwrap_or(80))
}

/// Whether a host of a URL is this Mac as seen by itself. The name is resolved, since an
/// address has many spellings and any name can point at it.
async fn leads_here(uri: &Uri) -> bool {
    let Some(host) = uri.host() else {
        return false;
    };
    let host = host.trim_matches(['[', ']']);
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") {
        return true;
    }
    let found = lookup_host((host, uri.port_u16().unwrap_or(80))).await;
    // A name that does not resolve leads nowhere.
    found.is_ok_and(|mut addresses| {
        addresses.any(|address| {
            let address = address.ip().to_canonical();
            address.is_loopback() || address.is_unspecified()
        })
    })
}
