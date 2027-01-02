//! Connections that stay open: WebSocket and server-sent events, one message at a time
//! (SPEC section 8).

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, MutexGuard, atomic::Ordering},
    time::{Duration, SystemTime},
};

use http_body_util::{BodyExt, StreamBody};
use hudsucker::{
    Body, Error,
    futures::{Sink, SinkExt, StreamExt, stream},
    hyper::{
        Request, Response, StatusCode, Uri,
        body::{Bytes, Frame},
        header::{
            ACCEPT, CONNECTION, CONTENT_ENCODING, CONTENT_LENGTH, HOST, HeaderMap, HeaderName,
            HeaderValue, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_EXTENSIONS, SEC_WEBSOCKET_KEY,
            SEC_WEBSOCKET_PROTOCOL, TRANSFER_ENCODING, UPGRADE,
        },
        upgrade::{self, OnUpgrade},
    },
    hyper_util::rt::TokioIo,
    rustls::ClientConfig,
    tokio_tungstenite::{
        Connector, WebSocketStream, client_async_tls_with_config, connect_async_tls_with_config,
        tungstenite::{
            self, Message,
            error::{ProtocolError, SubProtocolError},
            handshake::derive_accept_key,
            protocol::Role,
        },
    },
};
use tokio::{
    net::TcpStream,
    sync::mpsc::{self, UnboundedReceiver, UnboundedSender},
    time::timeout,
};

use super::{DeviceId, Event, NetworkProfile, RunningProxy, Shared, company::Route, lock};
use crate::capture::{Direction, LiveKind, LiveMessage};

/// How long one side has to take what is left after the connection is over.
const LINGER: Duration = Duration::from_secs(5);
/// The messages that may wait for a side that is slow to read.
const QUEUE: usize = 1024;
/// The most characters of a message that an event carries; the rest is asked for.
const PREVIEW: usize = 200;
/// The most of one event of a stream that is gathered before giving up on reading it.
const PENDING_LIMIT: usize = 1024 * 1024;

type Server = WebSocketStream<hudsucker::tokio_tungstenite::MaybeTlsStream<TcpStream>>;

/// What the user asks of a connection that is open.
pub enum Command {
    /// A message of the user's own, to the app or to the server.
    Send {
        direction: Direction,
        text: String,
    },
    /// A held message goes on to the app, as it is or with `text` in its place.
    Release {
        seq: u64,
        text: Option<String>,
    },
    ReleaseAll,
    Discard {
        seq: u64,
    },
    /// The connection is cut, with no goodbye.
    Drop,
}

/// A connection that takes commands.
pub struct Open {
    commands: UnboundedSender<Command>,
    device: DeviceId,
}

pub type Connections = HashMap<u64, Open>;

/// Takes a connection out of those that are open, however it ends.
struct Joined {
    shared: Arc<Shared>,
    id: u64,
    commands: UnboundedReceiver<Command>,
}

impl Drop for Joined {
    fn drop(&mut self) {
        self.shared.open().remove(&self.id);
        self.shared.send(Event::Closed { id: self.id });
    }
}

impl Shared {
    fn open(&self) -> MutexGuard<'_, Connections> {
        lock(&self.live)
    }

    fn holding(&self) -> bool {
        self.holding.load(Ordering::Relaxed)
    }

    /// Lists a connection as open and tells of it.
    fn join(
        self: &Arc<Self>,
        id: u64,
        device: DeviceId,
        kind: LiveKind,
        host: String,
        target: String,
    ) -> Joined {
        let (sender, commands) = mpsc::unbounded_channel();
        let open = Open {
            commands: sender,
            device,
        };
        self.open().insert(id, open);
        self.send(Event::Opened {
            id,
            kind,
            host,
            target,
        });
        Joined {
            shared: self.clone(),
            id,
            commands,
        }
    }

    fn command(&self, id: u64, command: Command) -> bool {
        self.open()
            .get(&id)
            .is_some_and(|open| open.commands.send(command).is_ok())
    }

    /// Cuts the connections of a device that lost its internet.
    pub(super) fn cut_if_offline(&self, device: DeviceId, network: NetworkProfile) {
        if network != NetworkProfile::Offline {
            return;
        }
        for open in self.open().values().filter(|open| open.device == device) {
            let _ = open.commands.send(Command::Drop);
        }
    }
}

impl RunningProxy {
    /// Holds the messages of the servers until they are released. Turned off, those that wait
    /// go on in the order they came.
    pub fn set_hold_messages(&self, hold: bool) {
        self.shared.holding.store(hold, Ordering::Relaxed);
        if !hold {
            for open in self.shared.open().values() {
                let _ = open.commands.send(Command::ReleaseAll);
            }
        }
    }

    /// Sends a message of the user's own. A stream of events only goes to the app. False when
    /// the connection is over.
    pub fn send_message(&self, id: u64, direction: Direction, text: String) -> bool {
        self.shared.command(id, Command::Send { direction, text })
    }

    /// Lets a held message go on to the app, with `text` in its place when given.
    pub fn release_message(&self, id: u64, seq: u64, text: Option<String>) -> bool {
        self.shared.command(id, Command::Release { seq, text })
    }

    /// The app never gets this held message.
    pub fn discard_message(&self, id: u64, seq: u64) -> bool {
        self.shared.command(id, Command::Discard { seq })
    }

    /// Cuts a connection. The app may open another.
    pub fn drop_connection(&self, id: u64) -> bool {
        self.shared.command(id, Command::Drop)
    }
}

/// Whether the request asks to turn the connection into a WebSocket.
pub fn asks_for_socket(request: &Request<Body>) -> bool {
    let headers = request.headers();
    let upgrade = headers.get(UPGRADE).and_then(|value| value.to_str().ok());
    upgrade.is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
        && headers.contains_key(SEC_WEBSOCKET_KEY)
}

/// Whether the request is for a stream of events.
pub fn asks_for_events(headers: &HeaderMap) -> bool {
    headers
        .get_all(ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| value.contains("text/event-stream"))
}

/// What the server made of the request for a WebSocket.
pub enum Opening {
    /// It accepted: the answer for the app, and what is left to do to pass the messages.
    Open(Response<Body>, Box<Relay>),
    /// It answered something else, which goes to the app as it is.
    Refused(Response<Body>),
}

/// Both ends of a WebSocket that the server accepted.
pub struct Relay {
    app: OnUpgrade,
    server: Server,
    host: String,
    target: String,
}

/// Opens the WebSocket to the server before answering the app, so that the app gets the answer
/// of the server.
pub async fn open(
    mut request: Request<Body>,
    upstream: Arc<ClientConfig>,
    company: Route,
) -> Result<Opening, String> {
    let uri = socket_uri(request.uri()).ok_or("that is not an address for a WebSocket")?;
    let headers = for_server(request.headers(), &uri);
    let key = headers.get(SEC_WEBSOCKET_KEY).cloned();
    let connected = match connect(&uri, headers.clone(), upstream.clone(), &company).await {
        // A server that takes no notice of the subprotocols is still a server the app talks to.
        Err(tungstenite::Error::Protocol(ProtocolError::SecWebSocketSubProtocolError(
            SubProtocolError::NoSubProtocol,
        ))) => {
            let mut headers = headers;
            headers.remove(SEC_WEBSOCKET_PROTOCOL);
            connect(&uri, headers, upstream, &company).await
        }
        connected => connected,
    };
    let (server, answer) = match connected {
        Ok(connected) => connected,
        Err(tungstenite::Error::Http(answer)) => {
            let (mut parts, body) = answer.into_parts();
            // Only what had arrived of the body is here, as it came on the wire: the headers
            // that told of its length would not be true of it.
            let chunked = parts.headers.remove(TRANSFER_ENCODING).is_some();
            parts.headers.remove(CONTENT_LENGTH);
            parts.headers.remove(CONNECTION);
            let body = body.filter(|_| !chunked).unwrap_or_default();
            let body = Body::from(http_body_util::Full::new(Bytes::from(body)));
            return Ok(Opening::Refused(Response::from_parts(parts, body)));
        }
        Err(error) => return Err(error.to_string()),
    };

    let (mut parts, _) = answer.into_parts();
    parts.status = StatusCode::SWITCHING_PROTOCOLS;
    parts.headers.remove(SEC_WEBSOCKET_EXTENSIONS);
    parts
        .headers
        .insert(CONNECTION, HeaderValue::from_static("Upgrade"));
    parts
        .headers
        .insert(UPGRADE, HeaderValue::from_static("websocket"));
    if let Some(accept) = key
        .map(|key| derive_accept_key(key.as_bytes()))
        .and_then(|accept| HeaderValue::from_str(&accept).ok())
    {
        parts.headers.insert(SEC_WEBSOCKET_ACCEPT, accept);
    }
    let relay = Relay {
        host: uri.host().unwrap_or_default().to_owned(),
        target: uri
            .path_and_query()
            .map_or_else(String::new, ToString::to_string),
        app: upgrade::on(&mut request),
        server,
    };
    let response = Response::from_parts(parts, Body::empty());
    Ok(Opening::Open(response, Box::new(relay)))
}

async fn connect(
    uri: &Uri,
    headers: HeaderMap,
    upstream: Arc<ClientConfig>,
    company: &Route,
) -> Result<(Server, Response<Option<Vec<u8>>>), tungstenite::Error> {
    let mut request = Request::new(());
    *request.uri_mut() = uri.clone();
    *request.headers_mut() = headers;
    let connector = Some(Connector::Rustls(upstream));
    let host = uri.host().unwrap_or_default();
    let Some(company) = company.to(host) else {
        return connect_async_tls_with_config(request, None, false, connector).await;
    };
    let secure = uri.scheme_str() == Some("wss");
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let stream = company.tunnel(host, port).await?;
    client_async_tls_with_config(request, stream, None, connector).await
}

fn socket_uri(uri: &Uri) -> Option<Uri> {
    let mut parts = uri.clone().into_parts();
    let secure = uri.scheme_str() == Some("https");
    parts.scheme = Some(if secure { "wss" } else { "ws" }.try_into().ok()?);
    Uri::from_parts(parts).ok()
}

/// The headers of the app, without those that are between it and the proxy.
fn for_server(headers: &HeaderMap, uri: &Uri) -> HeaderMap {
    let mut headers = headers.clone();
    // Compressed messages could not be read.
    headers.remove(SEC_WEBSOCKET_EXTENSIONS);
    headers.remove(HeaderName::from_static("proxy-connection"));
    headers.remove(HeaderName::from_static("proxy-authorization"));
    if !headers.contains_key(HOST) {
        let host = uri.authority().map(|authority| authority.as_str());
        if let Some(host) = host.and_then(|host| HeaderValue::from_str(host).ok()) {
            headers.insert(HOST, host);
        }
    }
    headers
}

/// What waits to be released, in the order it came. `seq` 0 is what is not a message, such as
/// the goodbye of the server, which must not overtake those before it.
struct Held<T>(VecDeque<(u64, T)>);

impl<T> Held<T> {
    fn new() -> Self {
        Self(VecDeque::new())
    }

    fn take(&mut self, seq: u64) -> Option<T> {
        let place = self.0.iter().position(|(held, _)| *held == seq)?;
        self.0.remove(place).map(|(_, item)| item)
    }

    /// What is no message and now has nothing before it.
    fn freed(&mut self) -> Option<T> {
        if self.0.front()?.0 == 0 {
            self.0.pop_front().map(|(_, item)| item)
        } else {
            None
        }
    }
}

/// Writes what is queued for one side, and says goodbye when nothing more will come.
async fn write(
    mut queue: mpsc::Receiver<Message>,
    mut to: impl Sink<Message, Error = tungstenite::Error> + Unpin,
) {
    while let Some(message) = queue.recv().await {
        if to.send(message).await.is_err() {
            return;
        }
    }
    let _ = to.close().await;
}

impl Relay {
    /// Passes the messages both ways until either side closes. `id` is that of the request
    /// that asked for the WebSocket.
    pub async fn run(self, shared: Arc<Shared>, id: u64, device: DeviceId) {
        let Ok(app) = self.app.await else { return };
        let app = WebSocketStream::from_raw_socket(TokioIo::new(app), Role::Server, None).await;
        let kind = LiveKind::WebSocket;
        let mut joined = shared.join(id, device, kind, self.host, self.target);

        let (app_sink, mut from_app) = app.split();
        let (server_sink, mut from_server) = self.server.split();
        let (to_app, app_queue) = mpsc::channel(QUEUE);
        let (to_server, server_queue) = mpsc::channel(QUEUE);
        let mut app_writer = tokio::spawn(write(app_queue, app_sink));
        let mut server_writer = tokio::spawn(write(server_queue, server_sink));
        let mut held = Held::new();
        let mut server_open = true;

        while server_open || !held.0.is_empty() {
            let going = tokio::select! {
                said = from_app.next() => match said {
                    Some(Ok(message)) => {
                        shared.heard(id, Direction::ToServer, &message, false);
                        to_server.send(message).await.is_ok()
                    }
                    _ => false,
                },
                said = from_server.next(), if server_open => match said {
                    Some(Ok(message)) => {
                        let wait = shared.holding() || !held.0.is_empty();
                        let kept = shared.heard(id, Direction::ToApp, &message, wait);
                        match kept {
                            Some(seq) if wait => {
                                held.0.push_back((seq, message));
                                true
                            }
                            None if wait && message.is_close() => {
                                held.0.push_back((0, message));
                                true
                            }
                            _ => to_app.send(message).await.is_ok(),
                        }
                    }
                    _ => {
                        server_open = false;
                        true
                    }
                },
                Some(command) = joined.commands.recv() => match command {
                    Command::Send { direction, text } => {
                        shared.simulated(id, direction, Bytes::from(text.clone()));
                        let to = match direction {
                            Direction::ToApp => &to_app,
                            Direction::ToServer => &to_server,
                        };
                        to.send(Message::text(text)).await.is_ok()
                    }
                    Command::Release { seq, text } => match held.take(seq) {
                        Some(message) => {
                            let message = shared.released(id, seq, text).map_or(message, Message::text);
                            to_app.send(message).await.is_ok()
                        }
                        None => true,
                    },
                    Command::ReleaseAll => {
                        let mut going = true;
                        while let Some((seq, message)) = held.0.pop_front() {
                            if seq > 0 {
                                shared.released(id, seq, None);
                            }
                            going &= to_app.send(message).await.is_ok();
                        }
                        going
                    }
                    Command::Discard { seq } => {
                        if held.take(seq).is_some() {
                            shared.send(Event::Discarded { id, seq });
                        }
                        true
                    }
                    Command::Drop => {
                        app_writer.abort();
                        server_writer.abort();
                        return;
                    }
                },
            };
            if !going {
                break;
            }
            while let Some(message) = held.freed() {
                if to_app.send(message).await.is_err() {
                    break;
                }
            }
        }

        drop((to_app, to_server));
        if timeout(LINGER, &mut app_writer).await.is_err() {
            app_writer.abort();
        }
        if timeout(LINGER, &mut server_writer).await.is_err() {
            server_writer.abort();
        }
    }
}

impl Shared {
    /// Keeps a message that went by and tells of it, and says its number. Nothing is kept of
    /// what is not a message, while the capture is paused, or of a request that was removed.
    fn heard(&self, id: u64, direction: Direction, message: &Message, held: bool) -> Option<u64> {
        let (data, text) = match message {
            Message::Text(text) => (Bytes::copy_from_slice(text.as_bytes()), true),
            Message::Binary(data) => (data.clone(), false),
            _ => return None,
        };
        if self.paused() {
            return None;
        }
        self.keep(id, direction, data, text, held, false)
    }

    /// Keeps a message the user made up, which is told even with the capture paused.
    fn simulated(&self, id: u64, direction: Direction, data: Bytes) {
        self.keep(id, direction, data, true, false, true);
    }

    fn keep(
        &self,
        id: u64,
        direction: Direction,
        data: Bytes,
        text: bool,
        held: bool,
        simulated: bool,
    ) -> Option<u64> {
        let at = SystemTime::now();
        let size = data.len() as u64;
        let preview = if text { preview(&data) } else { String::new() };
        let message = LiveMessage {
            seq: 0,
            direction,
            at,
            text,
            data,
            size,
            held,
            simulated,
        };
        let mut seq = None;
        self.captures()
            .change(id, |record| seq = Some(record.messages.push(message)));
        let seq = seq?;
        self.send(Event::Message {
            id,
            seq,
            direction,
            at,
            size,
            text,
            preview,
            held,
            simulated,
        });
        Some(seq)
    }

    /// Notes that a held message went on, and returns the text that takes its place.
    fn released(&self, id: u64, seq: u64, text: Option<String>) -> Option<String> {
        let mut now = None;
        self.captures().change(id, |record| {
            let replaced = text.clone().map(Bytes::from);
            now = record.messages.release(seq, replaced);
        });
        if let Some((data, is_text)) = now {
            let preview = if is_text {
                preview(&data)
            } else {
                String::new()
            };
            self.send(Event::Released {
                id,
                seq,
                size: data.len() as u64,
                preview,
            });
        }
        text
    }
}

fn preview(data: &[u8]) -> String {
    // Four bytes hold any character, so this is enough to cut at the right one.
    let start = &data[..data.len().min(PREVIEW * 4)];
    let text = String::from_utf8_lossy(start);
    text.chars().take(PREVIEW).collect()
}

/// A part of a stream of events, as it came on the wire.
struct Piece {
    raw: Bytes,
    /// Its lines, when it is an event and not only comments.
    event: Option<Bytes>,
}

/// Splits a stream of server-sent events into its events, as they pass.
#[derive(Default)]
struct Splitter {
    raw: Vec<u8>,
    line: Vec<u8>,
    block: Vec<u8>,
    /// The block has more than comments.
    says: bool,
    after_return: bool,
    lost: bool,
}

impl Splitter {
    /// The parts that `data` completes. Put together they are the bytes that came in.
    fn feed(&mut self, data: &[u8]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for &byte in data {
            let after_return = std::mem::replace(&mut self.after_return, byte == b'\r');
            self.raw.push(byte);
            match byte {
                // The second half of a line that ended with both.
                b'\n' if after_return => {}
                b'\n' | b'\r' => self.end_line(&mut pieces),
                _ => self.line.push(byte),
            }
            if self.raw.len() > PENDING_LIMIT {
                self.lost = true;
                self.line = vec![b'.'];
                self.block = Vec::new();
                pieces.push(Piece {
                    raw: Bytes::from(std::mem::take(&mut self.raw)),
                    event: None,
                });
            }
        }
        pieces
    }

    fn end_line(&mut self, pieces: &mut Vec<Piece>) {
        if self.line.is_empty() {
            let block = std::mem::take(&mut self.block);
            let says = std::mem::take(&mut self.says) && !std::mem::take(&mut self.lost);
            pieces.push(Piece {
                raw: Bytes::from(std::mem::take(&mut self.raw)),
                event: says.then(|| Bytes::from(block)),
            });
            return;
        }
        self.says |= self.line[0] != b':';
        if !self.block.is_empty() {
            self.block.push(b'\n');
        }
        self.block.append(&mut self.line);
    }

    /// What came after the last event that ended.
    fn rest(&mut self) -> Option<Bytes> {
        (!self.raw.is_empty()).then(|| Bytes::from(std::mem::take(&mut self.raw)))
    }
}

/// What the user typed as an event: as it is when written with the fields of one, or else as
/// its data.
fn as_event(text: &str) -> String {
    let fields = ["data:", "event:", "id:", "retry:", ":"];
    let lines = || text.lines().filter(|line| !line.is_empty());
    let written = lines().all(|line| fields.iter().any(|field| line.starts_with(field)));
    let lines: Vec<String> = lines()
        .map(|line| {
            if written {
                line.to_owned()
            } else {
                format!("data: {line}")
            }
        })
        .collect();
    lines.join("\n")
}

type Pieces = mpsc::Sender<Result<Frame<Bytes>, Error>>;

async fn hand(to_app: &Pieces, raw: Bytes) -> bool {
    to_app.send(Ok(Frame::data(raw))).await.is_ok()
}

/// Passes a stream of events to the app, one event at a time, until either side ends.
async fn pass_events(mut joined: Joined, mut body: Body, to_app: Pieces) {
    let shared = joined.shared.clone();
    let id = joined.id;
    let mut splitter = Splitter::default();
    let mut held = Held::new();
    let mut server_open = true;

    while server_open || !held.0.is_empty() {
        let going = tokio::select! {
            () = to_app.closed() => false,
            frame = body.frame(), if server_open => match frame {
                Some(Ok(frame)) => match frame.into_data() {
                    Ok(data) => {
                        let mut going = true;
                        for piece in splitter.feed(&data) {
                            let wait = shared.holding() || !held.0.is_empty();
                            let seq = piece
                                .event
                                .filter(|_| !shared.paused())
                                .and_then(|event| {
                                    shared.keep(id, Direction::ToApp, event, true, wait, false)
                                });
                            match seq {
                                Some(seq) if wait => held.0.push_back((seq, piece.raw)),
                                None if !held.0.is_empty() => held.0.push_back((0, piece.raw)),
                                _ => going &= hand(&to_app, piece.raw).await,
                            }
                        }
                        going
                    }
                    Err(trailers) => to_app.send(Ok(trailers)).await.is_ok(),
                },
                Some(Err(error)) => {
                    let _ = to_app.send(Err(error)).await;
                    false
                }
                None => {
                    server_open = false;
                    match splitter.rest() {
                        Some(rest) if held.0.is_empty() => hand(&to_app, rest).await,
                        Some(rest) => {
                            held.0.push_back((0, rest));
                            true
                        }
                        None => true,
                    }
                }
            },
            Some(command) = joined.commands.recv() => match command {
                Command::Send { direction: Direction::ToApp, text } => {
                    let event = as_event(&text);
                    let raw = Bytes::from(format!("{event}\n\n"));
                    shared.simulated(id, Direction::ToApp, Bytes::from(event));
                    hand(&to_app, raw).await
                }
                Command::Send { .. } => true,
                Command::Release { seq, text } => match held.take(seq) {
                    Some(raw) => {
                        let event = text.map(|text| as_event(&text));
                        let raw = shared
                            .released(id, seq, event)
                            .map_or(raw, |event| Bytes::from(format!("{event}\n\n")));
                        hand(&to_app, raw).await
                    }
                    None => true,
                },
                Command::ReleaseAll => {
                    let mut going = true;
                    while let Some((seq, raw)) = held.0.pop_front() {
                        if seq > 0 {
                            shared.released(id, seq, None);
                        }
                        going &= hand(&to_app, raw).await;
                    }
                    going
                }
                Command::Discard { seq } => {
                    if held.take(seq).is_some() {
                        shared.send(Event::Discarded { id, seq });
                    }
                    true
                }
                Command::Drop => {
                    let error = std::io::Error::other("cut by Mockeca");
                    let _ = to_app.send(Err(error.into())).await;
                    false
                }
            },
        };
        if !going {
            break;
        }
        while let Some(raw) = held.freed() {
            if !hand(&to_app, raw).await {
                break;
            }
        }
    }
}

/// The same stream of events, with each one told as it goes to the app. A compressed stream
/// cannot be read, and goes on untold.
pub fn listened(
    response: Response<Body>,
    shared: &Arc<Shared>,
    id: u64,
    device: DeviceId,
    host: String,
    target: String,
) -> Response<Body> {
    if response.headers().contains_key(CONTENT_ENCODING) {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    // What the user sends or edits changes the length.
    parts.headers.remove(CONTENT_LENGTH);
    let joined = shared.join(id, device, LiveKind::Events, host, target);
    let (to_app, pieces) = mpsc::channel(QUEUE);
    tokio::spawn(pass_events(joined, body, to_app));
    let pieces = stream::unfold(pieces, |mut pieces| async move {
        pieces.recv().await.map(|piece| (piece, pieces))
    });
    Response::from_parts(parts, Body::from(StreamBody::new(pieces)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(chunks: &[&str]) -> Vec<String> {
        let mut splitter = Splitter::default();
        let mut through = Vec::new();
        let events = chunks
            .iter()
            .flat_map(|chunk| splitter.feed(chunk.as_bytes()))
            .filter_map(|piece| {
                through.extend_from_slice(&piece.raw);
                piece.event
            })
            .map(|event| String::from_utf8(event.to_vec()).unwrap())
            .collect();
        // Nothing is lost or changed on the way.
        through.extend_from_slice(&splitter.rest().unwrap_or_default());
        assert_eq!(String::from_utf8(through).unwrap(), chunks.concat());
        events
    }

    #[test]
    fn an_empty_line_ends_an_event_however_the_lines_end() {
        assert_eq!(
            events(&["data: 1\n\ndata: 2\r\n\r\n"]),
            ["data: 1", "data: 2"]
        );
        assert_eq!(events(&["event: a\rdata: 1\r\r"]), ["event: a\ndata: 1"]);
    }

    #[test]
    fn an_event_split_in_pieces_is_one_event() {
        assert_eq!(events(&["da", "ta: 1\r", "\n", "\r\n"]), ["data: 1"]);
    }

    #[test]
    fn comments_alone_are_not_an_event_and_an_event_that_has_not_ended_waits() {
        assert_eq!(events(&[": ping\n\n"]), Vec::<String>::new());
        assert_eq!(events(&["data: 1\n"]), Vec::<String>::new());
    }

    #[test]
    fn an_event_too_large_to_gather_is_left_out() {
        let large = "x".repeat(PENDING_LIMIT + 10);

        assert_eq!(
            events(&["data: ", &large, "\n\n", "data: 2\n\n"]),
            ["data: 2"]
        );
    }

    #[test]
    fn what_is_typed_is_an_event_as_it_is_or_the_data_of_one() {
        assert_eq!(
            as_event("{\n  \"a\": 1\n}"),
            "data: {\ndata:   \"a\": 1\ndata: }"
        );
        assert_eq!(as_event("event: done\ndata: 2\n\n"), "event: done\ndata: 2");
    }

    #[test]
    fn a_preview_is_cut_between_characters() {
        let text = "é".repeat(PREVIEW + 5);

        assert_eq!(preview(text.as_bytes()).chars().count(), PREVIEW);
    }
}
