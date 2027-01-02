//! Connections that stay open: WebSocket and server-sent events, one message at a time
//! (SPEC section 8).

use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::{Duration, SystemTime},
};

use http_body_util::combinators::BoxBody;
use hudsucker::{
    Body, Error,
    futures::{Sink, SinkExt, Stream, StreamExt},
    hyper::{
        Request, Response, StatusCode, Uri,
        body::{Body as HttpBody, Bytes, Frame, SizeHint},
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
        Connector, WebSocketStream, connect_async_tls_with_config,
        tungstenite::{
            self, Message,
            error::{ProtocolError, SubProtocolError},
            handshake::derive_accept_key,
            protocol::Role,
        },
    },
};
use tokio::{net::TcpStream, time::timeout};

use super::{Event, Shared};
use crate::capture::{Direction, LiveKind};

/// How long one side has to close after the other did.
const LINGER: Duration = Duration::from_secs(5);
/// The most characters of a message that an event carries; the rest is asked for.
const PREVIEW: usize = 200;
/// The most of one event of a stream that is gathered before giving up on reading it.
const PENDING_LIMIT: usize = 1024 * 1024;

type Server = WebSocketStream<hudsucker::tokio_tungstenite::MaybeTlsStream<TcpStream>>;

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
) -> Result<Opening, String> {
    let uri = socket_uri(request.uri()).ok_or("that is not an address for a WebSocket")?;
    let headers = for_server(request.headers(), &uri);
    let key = headers.get(SEC_WEBSOCKET_KEY).cloned();
    let connected = match connect(&uri, headers.clone(), upstream.clone()).await {
        // A server that takes no notice of the subprotocols is still a server the app talks to.
        Err(tungstenite::Error::Protocol(ProtocolError::SecWebSocketSubProtocolError(
            SubProtocolError::NoSubProtocol,
        ))) => {
            let mut headers = headers;
            headers.remove(SEC_WEBSOCKET_PROTOCOL);
            connect(&uri, headers, upstream).await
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
) -> Result<(Server, Response<Option<Vec<u8>>>), tungstenite::Error> {
    let mut request = Request::new(());
    *request.uri_mut() = uri.clone();
    *request.headers_mut() = headers;
    let connector = Some(Connector::Rustls(upstream));
    connect_async_tls_with_config(request, None, false, connector).await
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

impl Relay {
    /// Passes the messages both ways until either side closes. `id` is that of the request
    /// that asked for the WebSocket.
    pub async fn run(self, shared: Arc<Shared>, id: u64) {
        let Ok(app) = self.app.await else { return };
        let app = WebSocketStream::from_raw_socket(TokioIo::new(app), Role::Server, None).await;
        shared.send(Event::Opened {
            id,
            kind: LiveKind::WebSocket,
            host: self.host,
            target: self.target,
        });
        let (to_app, from_app) = app.split();
        let (to_server, from_server) = self.server.split();
        let up = pass(&shared, id, Direction::ToServer, from_app, to_server);
        let down = pass(&shared, id, Direction::ToApp, from_server, to_app);
        tokio::pin!(up, down);
        tokio::select! {
            () = &mut up => drop(timeout(LINGER, down).await),
            () = &mut down => drop(timeout(LINGER, up).await),
        }
        shared.send(Event::Closed { id });
    }
}

async fn pass(
    shared: &Shared,
    id: u64,
    direction: Direction,
    mut from: impl Stream<Item = Result<Message, tungstenite::Error>> + Unpin,
    mut to: impl Sink<Message, Error = tungstenite::Error> + Unpin,
) {
    while let Some(Ok(message)) = from.next().await {
        match &message {
            Message::Text(text) => {
                let data = Bytes::copy_from_slice(text.as_bytes());
                shared.said(id, direction, data, true);
            }
            Message::Binary(data) => shared.said(id, direction, data.clone(), false),
            _ => {}
        }
        if to.send(message).await.is_err() {
            break;
        }
    }
    let _ = to.close().await;
}

impl Shared {
    /// Keeps a message that went through and tells of it. Nothing is kept while the capture
    /// is paused.
    fn said(&self, id: u64, direction: Direction, data: Bytes, text: bool) {
        if self.paused() {
            return;
        }
        let at = SystemTime::now();
        let size = data.len() as u64;
        let preview = if text { preview(&data) } else { String::new() };
        let mut kept = None;
        self.captures().change(id, |record| {
            kept = Some(record.messages.push(direction, at, data, text));
        });
        // A request that was removed from the list is not told about any more.
        if let Some(seq) = kept {
            self.send(Event::Message {
                id,
                seq,
                direction,
                at,
                size,
                text,
                preview,
            });
        }
    }
}

fn preview(data: &[u8]) -> String {
    // Four bytes hold any character, so this is enough to cut at the right one.
    let start = &data[..data.len().min(PREVIEW * 4)];
    let text = String::from_utf8_lossy(start);
    text.chars().take(PREVIEW).collect()
}

/// Splits a stream of server-sent events into its events, as they pass.
#[derive(Default)]
struct Splitter {
    line: Vec<u8>,
    block: Vec<u8>,
    /// The block has more than comments.
    says: bool,
    after_return: bool,
    lost: bool,
}

impl Splitter {
    /// The events that `data` completes, without the empty line that ends each one.
    fn feed(&mut self, data: &[u8]) -> Vec<Bytes> {
        let mut events = Vec::new();
        for &byte in data {
            let after_return = std::mem::replace(&mut self.after_return, byte == b'\r');
            match byte {
                // The second half of a line that ended with both.
                b'\n' if after_return => {}
                b'\n' | b'\r' => self.end_line(&mut events),
                _ => self.line.push(byte),
            }
            if self.line.len() + self.block.len() > PENDING_LIMIT {
                self.lost = true;
                self.line = Vec::new();
                self.block = Vec::new();
            }
        }
        events
    }

    fn end_line(&mut self, events: &mut Vec<Bytes>) {
        if self.line.is_empty() {
            let block = std::mem::take(&mut self.block);
            if std::mem::take(&mut self.says) && !std::mem::take(&mut self.lost) {
                events.push(Bytes::from(block));
            }
            return;
        }
        self.says |= self.line[0] != b':';
        if !self.block.is_empty() {
            self.block.push(b'\n');
        }
        self.block.append(&mut self.line);
    }
}

/// The body of a stream of events, which says each event as it goes by.
struct Events {
    body: Body,
    splitter: Splitter,
    shared: Arc<Shared>,
    id: u64,
    over: bool,
}

impl Events {
    fn over(&mut self) {
        if !std::mem::replace(&mut self.over, true) {
            self.shared.send(Event::Closed { id: self.id });
        }
    }
}

impl HttpBody for Events {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
        let frame = Pin::new(&mut self.body).poll_frame(cx);
        match &frame {
            Poll::Ready(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    for event in self.splitter.feed(data) {
                        self.shared.said(self.id, Direction::ToApp, event, true);
                    }
                }
            }
            Poll::Ready(Some(Err(_)) | None) => self.over(),
            Poll::Pending => {}
        }
        if self.body.is_end_stream() {
            self.over();
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        self.over();
    }
}

/// The same stream of events, with each one told as the app reads it. A compressed stream
/// cannot be read, and goes on untold.
pub fn listened(
    response: Response<Body>,
    shared: Arc<Shared>,
    id: u64,
    host: String,
    target: String,
) -> Response<Body> {
    if response.headers().contains_key(CONTENT_ENCODING) {
        return response;
    }
    shared.send(Event::Opened {
        id,
        kind: LiveKind::Events,
        host,
        target,
    });
    response.map(|body| {
        Body::from(BoxBody::new(Events {
            body,
            splitter: Splitter::default(),
            shared,
            id,
            over: false,
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(chunks: &[&str]) -> Vec<String> {
        let mut splitter = Splitter::default();
        chunks
            .iter()
            .flat_map(|chunk| splitter.feed(chunk.as_bytes()))
            .map(|event| String::from_utf8(event.to_vec()).unwrap())
            .collect()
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
    fn a_preview_is_cut_between_characters() {
        let text = "é".repeat(PREVIEW + 5);

        assert_eq!(preview(text.as_bytes()).chars().count(), PREVIEW);
    }
}
