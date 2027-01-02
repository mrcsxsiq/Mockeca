//! WebSockets and server-sent events through the proxy (SPEC section 8).

mod common;

use std::{sync::Arc, time::Duration};

use common::Bench;
use futures_util::{SinkExt, StreamExt};
use hudsucker::tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, client_async, client_async_tls_with_config,
    tungstenite::{self, Message, client::IntoClientRequest, handshake::client::Response},
};
use hyper::body::Bytes;
use mockeca_core::{
    capture::{Direction, LiveKind},
    hosts::HostAction,
    proxy::{DeviceId, DeviceSettings, Event, NetworkProfile},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_rustls::rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A tunnel through the proxy of the bench, as an app opens one.
async fn tunnel(bench: &Bench, authority: &str) -> Result<TcpStream, tungstenite::Error> {
    let mut stream = TcpStream::connect(bench.running.address()).await?;
    let connect = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
    stream.write_all(connect.as_bytes()).await?;
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        answer.push(stream.read_u8().await?);
    }
    Ok(stream)
}

/// A WebSocket to the origin of the bench.
async fn open(
    bench: &Bench,
    path: &str,
    headers: &[(&'static str, &'static str)],
) -> Result<(Socket, Response), tungstenite::Error> {
    let authority = format!("localhost:{}", bench.origin.port());
    let stream = tunnel(bench, &authority).await?;

    let mut roots = RootCertStore::empty();
    roots.add(bench.proxy_ca.clone()).unwrap();
    let tls = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let mut request = format!("wss://{authority}{path}").into_client_request()?;
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    let connector = Some(Connector::Rustls(Arc::new(tls)));
    client_async_tls_with_config(request, stream, None, connector).await
}

async fn next(socket: &mut Socket) -> Message {
    timeout(common::SOON, socket.next())
        .await
        .expect("no message")
        .expect("the socket closed")
        .unwrap()
}

/// The events until one that `ends` says is the last.
async fn until(bench: &mut Bench, ends: impl Fn(&Event) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    loop {
        let event = bench.next().await;
        let last = ends(&event);
        events.push(event);
        if last {
            return events;
        }
    }
}

fn messages(events: &[Event]) -> Vec<(u64, Direction, &str)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Message {
                seq,
                direction,
                preview,
                ..
            } => Some((*seq, *direction, preview.as_str())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_messages_of_a_websocket_are_listed_with_their_direction() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;

    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    socket
        .send(Message::text(r#"{"type":"ping"}"#))
        .await
        .unwrap();
    assert_eq!(next(&mut socket).await, Message::text(r#"{"type":"ping"}"#));
    socket
        .send(Message::binary(vec![0, 159, 146]))
        .await
        .unwrap();
    assert_eq!(next(&mut socket).await, Message::binary(vec![0, 159, 146]));
    socket.close(None).await.unwrap();

    let events = until(&mut bench, |event| matches!(event, Event::Closed { .. })).await;
    let id = events
        .iter()
        .find_map(|event| match event {
            Event::Opened {
                id,
                kind: LiveKind::WebSocket,
                host,
                target,
            } if host == "localhost" && target == "/socket" => Some(*id),
            _ => None,
        })
        .expect("the socket was not told as open");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Response { status: 101, .. }))
    );
    assert_eq!(
        messages(&events),
        [
            (1, Direction::ToApp, "hello"),
            (2, Direction::ToServer, r#"{"type":"ping"}"#),
            (3, Direction::ToApp, r#"{"type":"ping"}"#),
            (4, Direction::ToServer, ""),
            (5, Direction::ToApp, ""),
        ]
    );
    let binary = bench.running.message(id, 4).unwrap();
    assert!(!binary.text);
    assert_eq!((&binary.data[..], binary.size), (&[0, 159, 146][..], 3));
    assert_eq!(bench.running.message(id, 6), None);

    bench.running.clear_records();
    assert_eq!(bench.running.message(id, 1), None);
}

#[tokio::test]
async fn the_app_gets_the_subprotocol_of_the_server_and_no_compression_is_asked() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let headers = [
        ("sec-websocket-protocol", "graphql-transport-ws, graphql-ws"),
        ("sec-websocket-extensions", "permessage-deflate"),
    ];

    let (_, answer) = open(&bench, "/socket", &headers).await.unwrap();

    let header = |name: &str| {
        answer
            .headers()
            .get(name)
            .map(|value| value.to_str().unwrap())
    };
    assert_eq!(
        header("sec-websocket-protocol"),
        Some("graphql-transport-ws")
    );
    assert_eq!(header("x-asked-extensions"), Some("none"));
}

#[tokio::test]
async fn a_server_that_ignores_subprotocols_is_still_reached() {
    let bench = Bench::start("localhost", HostAction::Read).await;
    let headers = [("sec-websocket-protocol", "graphql-ws")];

    let opened = open(&bench, "/quiet", &headers).await;

    // The client of these tests insists on an answer to what it asked, so it says so itself;
    // what matters is that the proxy did not turn it into an error of its own.
    assert!(
        matches!(opened, Err(tungstenite::Error::Protocol(_))),
        "{opened:?}"
    );
}

#[tokio::test]
async fn a_websocket_that_the_server_refuses_gets_the_answer_of_the_server() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;

    let refused = open(&bench, "/refused", &[]).await;

    let Err(tungstenite::Error::Http(answer)) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(answer.status(), 401);
    assert_eq!(answer.body().as_deref(), Some(&b"who are you?"[..]));
    let events = until(&mut bench, |event| matches!(event, Event::Response { .. })).await;
    assert!(matches!(
        events.last(),
        Some(Event::Response { status: 401, .. })
    ));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Opened { .. }))
    );
}

#[tokio::test]
async fn a_websocket_without_tls_is_listed_too() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let authority = format!("localhost:{}", common::plain_origin().await.port());
    let stream = MaybeTlsStream::Plain(tunnel(&bench, &authority).await.unwrap());
    let request = format!("ws://{authority}/socket")
        .into_client_request()
        .unwrap();

    let (mut socket, _) = client_async(request, stream).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    socket.close(None).await.unwrap();

    let events = until(&mut bench, |event| matches!(event, Event::Closed { .. })).await;
    assert_eq!(messages(&events), [(1, Direction::ToApp, "hello")]);
}

#[tokio::test]
async fn a_websocket_to_a_server_that_is_not_there_says_why() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    // A port that was free a moment ago.
    let gone = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let authority = format!("localhost:{}", gone.local_addr().unwrap().port());
    drop(gone);
    let stream = MaybeTlsStream::Plain(tunnel(&bench, &authority).await.unwrap());
    let request = format!("ws://{authority}/socket")
        .into_client_request()
        .unwrap();

    let failed = client_async(request, stream).await;

    let Err(tungstenite::Error::Http(answer)) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(answer.status(), 502);
    let events = until(&mut bench, |event| matches!(event, Event::Failed { .. })).await;
    assert!(!events.is_empty());
}

#[tokio::test]
async fn nothing_is_kept_of_a_websocket_while_the_capture_is_paused() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));

    bench.running.set_paused(true);
    socket.send(Message::text("unseen")).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("unseen"));
    socket.close(None).await.unwrap();

    let events = until(&mut bench, |event| matches!(event, Event::Closed { .. })).await;
    assert_eq!(messages(&events), [(1, Direction::ToApp, "hello")]);
}

#[tokio::test]
async fn a_stream_of_events_is_listed_event_by_event_and_reaches_the_app_as_it_came() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let client = bench.client(bench.proxy_ca.clone());

    let answer = client
        .get(bench.https("localhost", "/events"))
        .header("accept", "text/event-stream")
        .header("accept-encoding", "gzip")
        .send()
        .await
        .unwrap();

    assert_eq!(answer.headers()["x-asked-encoding"], "none");
    assert_eq!(
        answer.text().await.unwrap(),
        "data: 1\n\n: still here\n\nevent: done\ndata: 2\n\n"
    );
    let events = until(&mut bench, |event| matches!(event, Event::Closed { .. })).await;
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Opened {
            kind: LiveKind::Events,
            ..
        }
    )));
    assert_eq!(
        messages(&events),
        [
            (1, Direction::ToApp, "data: 1"),
            (2, Direction::ToApp, "event: done\ndata: 2"),
        ]
    );
}

/// The id of the connection that the events say is open.
async fn opened(bench: &mut Bench) -> u64 {
    loop {
        if let Event::Opened { id, .. } = bench.next().await {
            return id;
        }
    }
}

/// The number of the next held message.
async fn held(bench: &mut Bench) -> u64 {
    loop {
        if let Event::Message {
            seq, held: true, ..
        } = bench.next().await
        {
            return seq;
        }
    }
}

/// Nothing arrives for a moment.
async fn silent(socket: &mut Socket) -> bool {
    timeout(Duration::from_millis(200), socket.next())
        .await
        .is_err()
}

#[tokio::test]
async fn a_held_message_reaches_the_app_only_when_released() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    let id = opened(&mut bench).await;
    bench.running.set_hold_messages(true);

    socket.send(Message::text("one")).await.unwrap();
    let first = held(&mut bench).await;
    assert!(silent(&mut socket).await);

    assert!(bench.running.release_message(id, first, None));
    assert_eq!(next(&mut socket).await, Message::text("one"));
    let released = until(&mut bench, |event| matches!(event, Event::Released { .. })).await;
    assert!(matches!(
        released.last(),
        Some(Event::Released { seq, size: 3, .. }) if *seq == first
    ));
    assert!(!bench.running.message(id, first).unwrap().held);
}

#[tokio::test]
async fn a_held_message_can_be_edited_or_discarded() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    let id = opened(&mut bench).await;
    bench.running.set_hold_messages(true);
    socket.send(Message::text("one")).await.unwrap();
    let first = held(&mut bench).await;
    socket.send(Message::text("two")).await.unwrap();
    let second = held(&mut bench).await;

    assert!(bench.running.discard_message(id, first));
    assert!(
        bench
            .running
            .release_message(id, second, Some("edited".to_owned()))
    );

    assert_eq!(next(&mut socket).await, Message::text("edited"));
    let kept = bench.running.message(id, second).unwrap();
    assert_eq!((&kept.data[..], kept.size), (&b"edited"[..], 6));
}

#[tokio::test]
async fn turning_the_hold_off_lets_the_messages_that_wait_go_in_order() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    bench.running.set_hold_messages(true);
    for text in ["one", "two"] {
        socket.send(Message::text(text)).await.unwrap();
        held(&mut bench).await;
    }

    bench.running.set_hold_messages(false);

    assert_eq!(next(&mut socket).await, Message::text("one"));
    assert_eq!(next(&mut socket).await, Message::text("two"));
}

#[tokio::test]
async fn a_message_of_ones_own_goes_to_either_side_and_says_so() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    let id = opened(&mut bench).await;

    assert!(
        bench
            .running
            .send_message(id, Direction::ToApp, "made up".to_owned())
    );
    assert_eq!(next(&mut socket).await, Message::text("made up"));
    // The server echoes what it gets, which shows that it got it.
    assert!(
        bench
            .running
            .send_message(id, Direction::ToServer, "for the server".to_owned())
    );
    assert_eq!(next(&mut socket).await, Message::text("for the server"));

    let simulated: Vec<u64> = until(&mut bench, |event| {
        matches!(event, Event::Message { seq: 4, .. })
    })
    .await
    .iter()
    .filter_map(|event| match event {
        Event::Message {
            seq,
            simulated: true,
            ..
        } => Some(*seq),
        _ => None,
    })
    .collect();
    assert_eq!(simulated, [2, 3]);
}

#[tokio::test]
async fn a_dropped_connection_ends_with_no_goodbye() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    let id = opened(&mut bench).await;

    assert!(bench.running.drop_connection(id));

    let ended = timeout(common::SOON, socket.next()).await.unwrap();
    assert!(matches!(ended, None | Some(Err(_))), "{ended:?}");
    until(&mut bench, |event| matches!(event, Event::Closed { .. })).await;
    assert!(!bench.running.drop_connection(id));
}

#[tokio::test]
async fn a_device_that_loses_its_internet_loses_its_connections() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    let (mut socket, _) = open(&bench, "/socket", &[]).await.unwrap();
    assert_eq!(next(&mut socket).await, Message::text("hello"));
    opened(&mut bench).await;
    let device = DeviceId::Local(bench.running.address().port());

    let offline = DeviceSettings {
        network: NetworkProfile::Offline,
        ..DeviceSettings::default()
    };
    assert!(bench.running.set_device(device, offline));

    until(&mut bench, |event| matches!(event, Event::Closed { .. })).await;
}

/// The next text of a stream of events, up to the empty line that ends it.
async fn event_of(
    body: &mut (impl futures_util::Stream<Item = reqwest::Result<Bytes>> + Unpin),
) -> String {
    let mut text = String::new();
    while !text.ends_with("\n\n") {
        let piece = timeout(common::SOON, body.next()).await.unwrap().unwrap();
        text.push_str(std::str::from_utf8(&piece.unwrap()).unwrap());
    }
    text
}

#[tokio::test]
async fn the_events_of_a_stream_are_held_edited_and_made_up() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.running.set_hold_messages(true);
    let client = bench.client(bench.proxy_ca.clone());
    let answer = client
        .get(bench.https("localhost", "/events"))
        .send()
        .await
        .unwrap();
    let mut body = answer.bytes_stream();
    let id = opened(&mut bench).await;
    let first = held(&mut bench).await;
    let second = held(&mut bench).await;

    assert!(
        bench
            .running
            .release_message(id, first, Some(r#"{"edited":true}"#.to_owned()))
    );
    assert_eq!(event_of(&mut body).await, "data: {\"edited\":true}\n\n");
    // What came between the two events follows the first, in its place.
    assert_eq!(event_of(&mut body).await, ": still here\n\n");
    assert!(
        bench
            .running
            .send_message(id, Direction::ToApp, "event: made\ndata: up".to_owned())
    );
    assert_eq!(event_of(&mut body).await, "event: made\ndata: up\n\n");
    // The server is done, but what it sent waits until it is decided.
    assert!(bench.running.discard_message(id, second));

    // The stream ends with nothing more in it.
    while let Some(piece) = timeout(common::SOON, body.next()).await.unwrap() {
        assert_eq!(piece.unwrap(), "");
    }
    until(&mut bench, |event| matches!(event, Event::Closed { .. })).await;
}

#[tokio::test]
async fn a_stream_of_events_can_be_cut() {
    let mut bench = Bench::start("localhost", HostAction::Read).await;
    bench.running.set_hold_messages(true);
    let client = bench.client(bench.proxy_ca.clone());
    let answer = client
        .get(bench.https("localhost", "/events"))
        .send()
        .await
        .unwrap();
    let id = opened(&mut bench).await;

    assert!(bench.running.drop_connection(id));

    assert!(answer.bytes().await.is_err());
}
