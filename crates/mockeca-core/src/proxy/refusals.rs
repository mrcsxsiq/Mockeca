//! Notices that an app refused the certificate of a host it was shown, as one that pins the
//! certificate of its server does, and one on a device that does not trust ours.
//!
//! `hudsucker` only logs the handshake that failed, inside spans that say which client asked
//! for which host. This reads those, which a test keeps true.

use std::{
    collections::HashMap,
    error::Error,
    fmt,
    net::SocketAddr,
    sync::{Arc, LazyLock, Mutex, MutexGuard, Once, PoisonError, Weak},
};

use tracing::{
    Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id},
    subscriber::Interest,
};
use tracing_subscriber::{
    Layer, Registry,
    layer::{Context, SubscriberExt},
    registry::LookupSpan,
};

use super::Shared;

/// The connections that asked for a tunnel to a host that is read, and have said nothing yet.
/// The log does not say which proxy it is about, and the address of a client does.
static WATCHED: LazyLock<Mutex<Watched>> = LazyLock::new(Mutex::default);

/// By the address of the client: the proxy it asked, and the port it asked it at.
type Watched = HashMap<SocketAddr, (Weak<Shared>, u16)>;

/// Far more than are ever open at once: past it, what was kept is dropped.
const MOST: usize = 4096;

fn watched() -> MutexGuard<'static, Watched> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A client asked for a tunnel whose certificate it is about to be shown.
pub(super) fn watch(client: SocketAddr, shared: &Arc<Shared>, via: u16) {
    let mut watched = watched();
    if watched.len() >= MOST {
        watched.clear();
    }
    watched.insert(client, (Arc::downgrade(shared), via));
}

/// The client said something inside the tunnel, or opened none: nothing is left to hear.
pub(super) fn settled(client: SocketAddr) {
    watched().remove(&client);
}

/// Listens to what the proxy logs. A program that already listens to its logs keeps doing so,
/// and then no refusal is noticed.
pub(super) fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let subscriber = Registry::default().with(Refusals);
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

/// How a handshake that failed ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    /// The client said it does not accept the certificate.
    Refused,
    /// The client left. Some refuse so; one that only gave up does too.
    Left,
}

fn ending(reason: &str) -> Option<Ending> {
    const ALERTS: [&str; 6] = [
        "UnknownCA",
        "BadCertificate",
        "CertificateUnknown",
        "UnsupportedCertificate",
        "CertificateExpired",
        "CertificateRevoked",
    ];
    if let Some((_, alert)) = reason.split_once("received fatal alert: ") {
        return ALERTS
            .iter()
            .any(|known| alert.starts_with(known))
            .then_some(Ending::Refused);
    }
    reason.contains("handshake eof").then_some(Ending::Left)
}

struct Refusals;

/// What the span of a connection says of it.
struct Asked {
    client: SocketAddr,
    uri: String,
}

#[derive(Default)]
struct Fields {
    client: Option<String>,
    uri: Option<String>,
    message: String,
    error: String,
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let text = format!("{value:?}");
        match field.name() {
            "client_addr" => self.client = Some(text),
            "uri" => self.uri = Some(text),
            "message" => self.message = text,
            "error" => self.error = text,
            _ => {}
        }
    }

    fn record_error(&mut self, field: &Field, value: &(dyn Error + 'static)) {
        if field.name() == "error" {
            self.error = value.to_string();
        }
    }
}

/// Only what the proxy says of connections and of failures: the rest costs nothing.
fn wanted(metadata: &Metadata<'_>) -> bool {
    metadata.target().starts_with("hudsucker")
        && (metadata.is_span() || *metadata.level() == Level::ERROR)
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Refusals {
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if wanted(metadata) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>, _context: Context<'_, S>) -> bool {
        wanted(metadata)
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let mut fields = Fields::default();
        attributes.record(&mut fields);
        let client = fields.client.and_then(|client| client.parse().ok());
        if let (Some(client), Some(uri), Some(span)) = (client, fields.uri, context.span(id)) {
            span.extensions_mut().insert(Asked { client, uri });
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        if fields.message != "Failed to establish TLS connection" {
            return;
        }
        let Some(ending) = ending(&fields.error) else {
            return;
        };
        let asked = context.event_scope(event).and_then(|mut scope| {
            scope.find_map(|span| {
                let extensions = span.extensions();
                let asked = extensions.get::<Asked>()?;
                Some((asked.client, asked.uri.clone()))
            })
        });
        let Some((client, uri)) = asked else {
            return;
        };
        // "api.example.com:443"
        let host = uri.rsplit_once(':').map_or(uri.as_str(), |(host, _)| host);
        let found = watched().remove(&client);
        if let Some((shared, via)) = found
            && let Some(shared) = shared.upgrade()
        {
            shared.refused(client, host.trim_matches(['[', ']']), ending, via);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_certificate_alert_or_a_client_that_leaves_counts() {
        let said = |reason| ending(reason);

        assert_eq!(
            said("received fatal alert: UnknownCA"),
            Some(Ending::Refused)
        );
        assert_eq!(
            said("received fatal alert: CertificateUnknown"),
            Some(Ending::Refused)
        );
        assert_eq!(said("tls handshake eof"), Some(Ending::Left));
        assert_eq!(said("received fatal alert: ProtocolVersion"), None);
        assert_eq!(
            said("peer is incompatible: no cipher suites in common"),
            None
        );
    }
}
