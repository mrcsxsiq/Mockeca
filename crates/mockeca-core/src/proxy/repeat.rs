//! Sends a captured request again, through the proxy itself, so that it is answered, listed and
//! stopped as any other (SPEC section 7).

use std::net::{Ipv4Addr, SocketAddr};

use http_body_util::{BodyExt, Full};
use hudsucker::{
    hyper::{
        Method, Request,
        body::Bytes,
        client::conn::http1,
        header::{
            CONNECTION, CONTENT_LENGTH, HOST, HeaderName, HeaderValue, PROXY_AUTHORIZATION,
            TRANSFER_ENCODING, UPGRADE,
        },
    },
    hyper_util::rt::TokioIo,
};
use tokio::net::TcpStream;

use crate::capture::Record;

/// Why a request cannot be sent again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CannotRepeat {
    #[error("the request is no longer kept")]
    Gone,
    #[error("the body of the request was too large to keep")]
    NotKept,
    #[error("a WebSocket cannot be repeated")]
    WebSocket,
}

/// The request of `record` as a proxy takes it: with the whole address in its first line.
pub(super) fn request(record: &Record) -> Result<Request<Full<Bytes>>, CannotRepeat> {
    let body = &record.request.body;
    if body.size > 0 && body.bytes.is_empty() {
        return Err(CannotRepeat::NotKept);
    }
    if record.request.headers.contains_key(UPGRADE) {
        return Err(CannotRepeat::WebSocket);
    }

    let mut request = Request::new(Full::new(body.bytes.clone()));
    *request.method_mut() = record.method.clone();
    *request.uri_mut() = record.url.parse().map_err(|_| CannotRepeat::Gone)?;
    let host = request.uri().authority().map(|it| it.as_str().to_owned());

    let headers = request.headers_mut();
    *headers = record.request.headers.clone();
    // These are of one connection, and the body goes whole.
    for name in [
        CONNECTION,
        CONTENT_LENGTH,
        PROXY_AUTHORIZATION,
        TRANSFER_ENCODING,
        HeaderName::from_static("keep-alive"),
        HeaderName::from_static("proxy-connection"),
    ] {
        headers.remove(name);
    }
    // `HTTP/2` says the host in the address alone.
    if !headers.contains_key(HOST)
        && let Some(host) = host.and_then(|host| HeaderValue::from_str(&host).ok())
    {
        headers.insert(HOST, host);
    }
    let sends = matches!(record.method, Method::POST | Method::PUT | Method::PATCH);
    if sends || !body.bytes.is_empty() {
        headers.insert(CONTENT_LENGTH, body.bytes.len().into());
    }
    Ok(request)
}

/// Sends it to the proxy that listens at `address`, and takes the whole answer. What happens
/// to it is told by the events of the proxy, as for a request of an app.
pub(super) async fn send(
    address: SocketAddr,
    request: Request<Full<Bytes>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let address = match address.ip().is_unspecified() {
        true => SocketAddr::from((Ipv4Addr::LOCALHOST, address.port())),
        false => address,
    };
    let stream = TcpStream::connect(address).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    let mut answer = sender.send_request(request).await?.into_body();
    // The app of a request has its answer only once it has read all of it.
    while answer.frame().await.transpose()?.is_some() {}
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use hudsucker::hyper::HeaderMap;

    use super::*;
    use crate::capture::{BODY_LIMIT, Kept};

    fn record(headers: &[(&'static str, &'static str)], body: Vec<u8>) -> Record {
        let headers: HeaderMap = headers
            .iter()
            .map(|(name, value)| {
                (
                    HeaderName::from_static(name),
                    HeaderValue::from_static(value),
                )
            })
            .collect();
        let url = "https://api.example.com:8443/pay".to_owned();
        let mut record = Record::new(Method::POST, url, headers, Instant::now());
        record.request.body = Kept::whole(body.into());
        record
    }

    #[test]
    fn the_headers_of_one_connection_are_left_behind() {
        let sent = record(
            &[
                ("connection", "keep-alive"),
                ("proxy-connection", "keep-alive"),
                ("transfer-encoding", "chunked"),
                ("authorization", "Bearer abc"),
            ],
            b"{}".to_vec(),
        );

        let request = request(&sent).unwrap();

        let headers = request.headers();
        assert_eq!(headers.len(), 3, "{headers:?}");
        assert_eq!(headers["authorization"], "Bearer abc");
        assert_eq!(headers[HOST], "api.example.com:8443");
        assert_eq!(headers[CONTENT_LENGTH], "2");
    }

    #[test]
    fn what_cannot_go_again_is_refused() {
        let large = record(&[], vec![0; BODY_LIMIT + 1]);
        assert_eq!(request(&large).err(), Some(CannotRepeat::NotKept));

        let socket = record(&[("upgrade", "websocket")], Vec::new());
        assert_eq!(request(&socket).err(), Some(CannotRepeat::WebSocket));
    }
}
