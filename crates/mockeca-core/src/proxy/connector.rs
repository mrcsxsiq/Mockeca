//! The connections to servers, with how long each part of making them took.

use std::{
    future::Future,
    io::{self, IoSlice},
    pin::Pin,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use hudsucker::{
    hyper::{Uri, rt},
    hyper_util::{
        client::legacy::connect::{
            Connected, Connection, HttpConnector,
            dns::{GaiAddrs, GaiResolver, Name},
        },
        rt::TokioIo,
    },
    rustls::ClientConfig,
};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder, MaybeHttpsStream};
use tokio::net::TcpStream;
use tower_service::Service;

use super::company::Route;
use crate::capture::Opened;

type BoxError = Box<dyn std::error::Error + Send + Sync>;
type Boxed<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// What the parts of one connection took, filled in while it is made.
#[derive(Debug, Default, Clone, Copy)]
struct Parts {
    dns: Duration,
    /// Name and TCP together.
    reached: Duration,
}

tokio::task_local! {
    static PARTS: Arc<Mutex<Parts>>;
}

fn note(change: impl FnOnce(&mut Parts)) {
    // Outside a connection that is being timed there is nothing to note.
    let _ =
        PARTS.try_with(|parts| change(&mut parts.lock().unwrap_or_else(PoisonError::into_inner)));
}

#[derive(Debug, Clone)]
struct Resolver(GaiResolver);

impl Service<Name> for Resolver {
    type Response = GaiAddrs;
    type Error = io::Error;
    type Future = Boxed<GaiAddrs, io::Error>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.0.poll_ready(cx)
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let resolving = self.0.call(name);
        Box::pin(async move {
            let started = Instant::now();
            let addresses = resolving.await?;
            note(|parts| parts.dns = started.elapsed());
            Ok(addresses)
        })
    }
}

#[derive(Debug, Clone)]
struct Tcp {
    direct: HttpConnector<Resolver>,
    company: Route,
}

impl Service<Uri> for Tcp {
    type Response = TokioIo<TcpStream>;
    type Error = BoxError;
    type Future = Boxed<Self::Response, BoxError>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        self.direct.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let host = uri.host().unwrap_or_default().to_owned();
        if let Some(company) = self.company.to(&host) {
            let secure = uri.scheme_str() == Some("https");
            let port = uri.port_u16().unwrap_or(443);
            return Box::pin(async move {
                let started = Instant::now();
                // A request without TLS is sent to the proxy whole; the rest goes in a tunnel.
                let stream = match secure {
                    true => company.tunnel(&host, port).await?,
                    false => company.reach().await?,
                };
                note(|parts| parts.reached = started.elapsed());
                Ok(TokioIo::new(stream))
            });
        }
        let connecting = self.direct.call(uri);
        Box::pin(async move {
            let started = Instant::now();
            let stream = connecting.await?;
            note(|parts| parts.reached = started.elapsed());
            Ok(stream)
        })
    }
}

/// What is known of a connection, for every answer that comes over it.
#[derive(Debug, Clone, Copy)]
pub struct Link {
    pub opened: Opened,
    /// `None` without TLS.
    pub tls_version: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct Connector {
    https: HttpsConnector<Tcp>,
    /// The same, offering no HTTP/2 to the server.
    older: HttpsConnector<Tcp>,
    http2: Arc<AtomicBool>,
    company: Route,
}

impl Connector {
    pub(super) fn new(tls: ClientConfig, company: Route) -> Self {
        let mut http = HttpConnector::new_with_resolver(Resolver(GaiResolver::new()));
        http.enforce_http(false);
        let tcp = Tcp {
            direct: http,
            company: company.clone(),
        };
        let builder = || {
            HttpsConnectorBuilder::new()
                .with_tls_config(tls.clone())
                .https_or_http()
                .enable_http1()
        };
        Self {
            https: builder().enable_http2().wrap_connector(tcp.clone()),
            older: builder().wrap_connector(tcp),
            http2: Arc::new(AtomicBool::new(true)),
            company,
        }
    }

    pub(super) fn set_http2(&self, on: bool) {
        self.http2.store(on, Ordering::Relaxed);
    }
}

impl Service<Uri> for Connector {
    type Response = Stream;
    type Error = BoxError;
    type Future = Boxed<Stream, BoxError>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        match self.http2.load(Ordering::Relaxed) {
            true => self.https.poll_ready(cx),
            false => self.older.poll_ready(cx),
        }
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        // Such a request names the server in its first line, for the proxy to read.
        let whole = uri.scheme_str() != Some("https")
            && self.company.to(uri.host().unwrap_or_default()).is_some();
        let connecting = match self.http2.load(Ordering::Relaxed) {
            true => self.https.call(uri),
            false => self.older.call(uri),
        };
        Box::pin(async move {
            let started = Instant::now();
            let parts = Arc::new(Mutex::new(Parts::default()));
            let io = PARTS.scope(parts.clone(), connecting).await?;
            let total = started.elapsed();
            let parts = *parts.lock().unwrap_or_else(PoisonError::into_inner);
            let tls_version = match &io {
                MaybeHttpsStream::Http(_) => None,
                MaybeHttpsStream::Https(tls) => {
                    let version = tls.inner().get_ref().1.protocol_version();
                    Some(
                        version.map_or("TLS", |version| match format!("{version:?}").as_str() {
                            "TLSv1_3" => "TLS 1.3",
                            "TLSv1_2" => "TLS 1.2",
                            _ => "TLS",
                        }),
                    )
                }
            };
            let opened = Opened {
                dns: parts.dns,
                tcp: parts.reached.saturating_sub(parts.dns),
                tls: tls_version.map(|_| total.saturating_sub(parts.reached)),
                at: Instant::now(),
            };
            Ok(Stream {
                io,
                whole,
                link: Link {
                    opened,
                    tls_version,
                },
            })
        })
    }
}

/// The stream of a connection, which hands its [`Link`] on to the answers.
pub struct Stream {
    io: MaybeHttpsStream<TokioIo<TcpStream>>,
    link: Link,
    /// Whether requests go to the company proxy with the whole address.
    whole: bool,
}

impl Connection for Stream {
    fn connected(&self) -> Connected {
        self.io.connected().proxy(self.whole).extra(self.link)
    }
}

impl rt::Read for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buffer)
    }
}

impl rt::Write for Stream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buffer)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffers: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write_vectored(cx, buffers)
    }
}
