//! Who may use the proxy, and where it listens for devices.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use hudsucker::hyper::{Method, StatusCode};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
};

use super::{
    gate::{Asked, gate},
    *,
};
use crate::secrets::InMemory;

const PHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X)";

async fn proxy() -> (RunningProxy, UnboundedReceiver<Event>) {
    let config = Config {
        listen: SocketAddr::from(([127, 0, 0, 1], 0)),
        hosts: HostPolicy::default(),
        authority: CertificateAuthority::load_or_create(&InMemory::default()).unwrap(),
        extra_roots: Vec::new(),
    };
    let (sender, events) = unbounded_channel();
    (start(config, sender).await.unwrap(), events)
}

fn asked(from: IpAddr, method: Method, uri: &str) -> Asked {
    Asked {
        from,
        method,
        uri: uri.parse().unwrap(),
        agent: Some(PHONE.to_owned()),
    }
}

#[tokio::test]
async fn a_device_carries_nothing_until_it_is_allowed() {
    let (running, mut events) = proxy().await;
    let port = running.address().port();
    let phone = IpAddr::from([192, 168, 0, 52]);
    let shared = running.shared.clone();
    let status = async |method: Method, uri: &str| {
        let response = gate(&shared, asked(phone, method, uri)).await;
        response.map(|response| response.status())
    };
    running
        .shared
        .set_network_address(Some(IpAddr::from([192, 168, 0, 14])));
    let own = format!("http://192.168.0.14:{port}");

    assert_eq!(
        status(Method::GET, "http://api.example.com/users").await,
        Some(StatusCode::FORBIDDEN)
    );
    let name = "iPhone, iOS 26".to_owned();
    assert_eq!(
        events.try_recv().unwrap(),
        Event::DeviceAsks {
            address: phone,
            name
        }
    );
    assert_eq!(
        status(Method::CONNECT, "api.example.com:443").await,
        Some(StatusCode::FORBIDDEN)
    );
    assert!(events.try_recv().is_err(), "asked twice");
    // The certificate is there before the answer, asked either way.
    assert_eq!(status(Method::GET, "/cert").await, Some(StatusCode::OK));
    assert_eq!(
        status(Method::GET, &format!("{own}/cert")).await,
        Some(StatusCode::OK)
    );
    // With the capture paused it is refused all the same.
    running.set_paused(true);
    assert_eq!(
        status(Method::GET, "http://api.example.com/").await,
        Some(StatusCode::FORBIDDEN)
    );
    running.set_paused(false);

    assert!(running.decide_device(phone, true).unwrap());

    assert_eq!(
        status(Method::GET, "http://api.example.com/users").await,
        None
    );
    assert_eq!(status(Method::CONNECT, "api.example.com:443").await, None);
    assert_eq!(status(Method::GET, "http://192.168.0.14:3000/").await, None);
    for mine in [
        "http://127.0.0.1:3000/",
        "http://localhost/",
        "http://[::1]:8000/",
        "http://app.localhost./",
        "http://0.0.0.0:3000/",
        // Other ways to write the same address.
        "http://127.1/",
        "http://2130706433/",
        "http://[::ffff:127.0.0.1]/",
    ] {
        assert_eq!(
            status(Method::GET, mine).await,
            Some(StatusCode::FORBIDDEN),
            "{mine}"
        );
    }
    let connect = format!("192.168.0.14:{port}");
    assert_eq!(
        status(Method::CONNECT, &connect).await,
        Some(StatusCode::FORBIDDEN)
    );
    assert_eq!(running.known_devices().len(), 1);
    assert!(running.forget_device(phone).unwrap());
    assert_eq!(
        status(Method::GET, "http://api.example.com/").await,
        Some(StatusCode::FORBIDDEN)
    );
    running.stop().await;
}

#[tokio::test]
async fn without_approval_a_new_device_joins_and_is_said_once() {
    let (running, mut events) = proxy().await;
    let phone = IpAddr::from([192, 168, 0, 52]);
    let shared = running.shared.clone();
    running.set_only_approved(false);

    let first = gate(
        &shared,
        asked(phone, Method::GET, "http://api.example.com/"),
    )
    .await;
    let second = gate(
        &shared,
        asked(phone, Method::GET, "http://api.example.com/"),
    )
    .await;

    assert!(first.is_none() && second.is_none());
    let name = "iPhone, iOS 26".to_owned();
    assert_eq!(
        events.try_recv().unwrap(),
        Event::DeviceJoined {
            address: phone,
            name
        }
    );
    assert!(events.try_recv().is_err(), "joined twice");
    assert!(running.known_devices()[0].allowed);
    // What only this Mac can reach stays so.
    let mine = gate(&shared, asked(phone, Method::GET, "http://127.0.0.1:3000/")).await;
    assert_eq!(mine.unwrap().status(), StatusCode::FORBIDDEN);
    running.stop().await;
}

#[tokio::test]
async fn this_mac_is_never_asked_about() {
    let (running, mut events) = proxy().await;
    let here = IpAddr::from([127, 0, 0, 1]);
    let shared = running.shared.clone();

    let answer = async |uri: &str| gate(&shared, asked(here, Method::GET, uri)).await;

    assert!(answer("http://api.example.com/").await.is_none());
    assert!(answer("http://127.0.0.1:1/").await.is_none());
    assert_eq!(answer("/").await.unwrap().status(), StatusCode::BAD_REQUEST);
    assert!(events.try_recv().is_err());
    running.stop().await;
}

async fn answer(address: SocketAddr) -> Option<String> {
    let mut stream = TcpStream::connect(address).await.ok()?;
    let asked = b"GET /cert HTTP/1.1\r\nHost: mac\r\nConnection: close\r\n\r\n";
    stream.write_all(asked).await.ok()?;
    let mut text = String::new();
    stream.read_to_string(&mut text).await.ok()?;
    Some(text)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_network_port_is_open_only_while_it_is_needed() {
    let (mut running, _events) = proxy().await;
    // Another address of this Mac stands for the one it has on the network.
    let network = LocalNetwork {
        address: Ipv6Addr::LOCALHOST.into(),
        router: "aa:bb".to_owned(),
    };
    let there = SocketAddr::new(network.address, running.address().port());
    let closed = running.follow_network(false, Some(&network)).await.unwrap();
    assert_eq!(closed, None);
    assert_eq!(answer(there).await, None);

    let open = running.follow_network(true, Some(&network)).await.unwrap();
    assert_eq!(open, Some(there));
    // Asked again, nothing changes.
    let still = running.follow_network(true, Some(&network)).await.unwrap();
    assert_eq!(still, Some(there));
    assert!(answer(there).await.unwrap().starts_with("HTTP/1.1 200"));

    let shut = running.follow_network(false, Some(&network)).await.unwrap();
    assert_eq!(shut, None);
    assert_eq!(answer(there).await, None);

    // One that is allowed keeps it open, on its network only.
    running
        .shared
        .approvals()
        .admit([192, 168, 0, 52].into(), None);
    running
        .decide_device([192, 168, 0, 52].into(), true)
        .unwrap();
    let kept = running.follow_network(false, Some(&network)).await.unwrap();
    assert_eq!(kept, Some(there));
    let elsewhere = LocalNetwork {
        router: "cc:dd".to_owned(),
        ..network
    };
    let moved = running.follow_network(false, Some(&elsewhere)).await;
    assert_eq!(moved.unwrap(), None);
    assert_eq!(running.follow_network(true, None).await.unwrap(), None);
    running.stop().await;
}
