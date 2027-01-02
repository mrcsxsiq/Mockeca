//! The lines that `mockeca run` prints.
//!
//! The terminal may well be a log that is kept, so a query string, where tokens often travel,
//! is never printed.

use std::collections::HashMap;

use mockeca_core::{
    capture::{Direction, LiveKind},
    proxy::Event,
};

/// Requests waiting for their answer, by id.
pub struct Lines(pub HashMap<u64, String>);

impl Lines {
    /// The line for `event`, if it completes one.
    pub fn line(&mut self, event: Event) -> Option<String> {
        match event {
            Event::Request {
                id,
                method,
                scheme,
                host,
                port,
                target,
                via: _,
                from: _,
                at: _,
            } => {
                let port = port.map_or_else(String::new, |port| format!(":{port}"));
                let path = target.split('?').next().unwrap_or_default();
                self.0
                    .insert(id, format!("{method} {scheme}://{host}{port}{path}"));
                None
            }
            Event::Response { id, status } => self
                .0
                .remove(&id)
                .map(|request| format!("{request} {status}")),
            Event::Failed { id, reason } => self
                .0
                .remove(&id)
                .map(|request| format!("{request} failed: {reason}")),
            Event::PassedThrough { host, .. } => Some(format!("{host} passed through")),
            Event::Blocked { host } => Some(format!("{host} blocked")),
            Event::DeviceJoined { name, .. } => Some(format!("{name} uses the proxy")),
            Event::Refused {
                host,
                trusted: true,
                ..
            } => Some(format!(
                "{host} refused the certificate: the app accepts only the server's own"
            )),
            Event::Refused { host, .. } => Some(format!(
                "{host} refused the certificate: the client does not trust it, or accepts only \
                 the server's own"
            )),
            Event::Answered { id, status, .. } => self
                .0
                .remove(&id)
                .map(|request| format!("{request} {status} mocked")),
            Event::Dropped { id, .. } => self
                .0
                .remove(&id)
                .map(|request| format!("{request} dropped")),
            Event::Stalled { id, .. } => self
                .0
                .remove(&id)
                .map(|request| format!("{request} left without an answer")),
            // Only the sizes: what is said may well carry a secret.
            Event::Opened {
                id,
                kind,
                host,
                target,
            } => {
                let kind = match kind {
                    LiveKind::WebSocket => "WebSocket",
                    LiveKind::Events => "events",
                };
                let path = target.split('?').next().unwrap_or_default();
                self.0.insert(id, format!("{kind} {host}{path}"));
                None
            }
            Event::Message {
                id,
                direction,
                size,
                ..
            } => self.0.get(&id).map(|connection| {
                let to = match direction {
                    Direction::ToServer => "to the server",
                    Direction::ToApp => "to the app",
                };
                format!("{connection}: {size} B {to}")
            }),
            Event::Closed { id } => self
                .0
                .remove(&id)
                .map(|connection| format!("{connection} closed")),
            // The command line sets no breakpoint, the steps are for the log screen, and the
            // line of an answer does not wait for its end.
            // The command line is never open to the network, so no device asks it.
            Event::Held { .. }
            | Event::GaveUp { .. }
            | Event::Log { .. }
            | Event::Done { .. }
            | Event::DeviceAsks { .. }
            // The command line holds no message.
            | Event::Released { .. }
            | Event::Discarded { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    #[test]
    fn a_request_is_printed_with_its_status_and_without_its_query() {
        let mut lines = Lines(HashMap::new());
        let request = Event::Request {
            id: 7,
            method: "GET".to_owned(),
            scheme: "https".to_owned(),
            host: "api.example.com".to_owned(),
            port: Some(8443),
            target: "/users?access_token=secret".to_owned(),
            via: 9090,
            from: None,
            at: SystemTime::now(),
        };

        assert_eq!(lines.line(request), None);
        assert_eq!(
            lines.line(Event::Response { id: 7, status: 200 }),
            Some("GET https://api.example.com:8443/users 200".to_owned())
        );
        assert!(lines.0.is_empty());
    }

    #[test]
    fn a_message_is_printed_with_its_direction_and_size_and_without_what_it_says() {
        let mut lines = Lines(HashMap::new());
        let opened = Event::Opened {
            id: 7,
            kind: LiveKind::WebSocket,
            host: "api.example.com".to_owned(),
            target: "/live?access_token=secret".to_owned(),
        };
        let message = Event::Message {
            id: 7,
            seq: 1,
            direction: Direction::ToServer,
            at: SystemTime::now(),
            size: 33,
            text: true,
            preview: "secret".to_owned(),
            held: false,
            simulated: false,
        };

        assert_eq!(lines.line(opened), None);
        assert_eq!(
            lines.line(message),
            Some("WebSocket api.example.com/live: 33 B to the server".to_owned())
        );
        assert_eq!(
            lines.line(Event::Closed { id: 7 }),
            Some("WebSocket api.example.com/live closed".to_owned())
        );
        assert!(lines.0.is_empty());
    }

    #[test]
    fn a_refused_certificate_is_said_with_what_may_explain_it() {
        let mut lines = Lines(HashMap::new());
        let refused = |trusted| Event::Refused {
            host: "api.example.com".to_owned(),
            from: None,
            via: 9090,
            trusted,
        };

        let pinned = lines.line(refused(true)).unwrap();
        let either = lines.line(refused(false)).unwrap();

        assert!(
            pinned.ends_with("the app accepts only the server's own"),
            "{pinned}"
        );
        assert!(either.contains("does not trust it"), "{either}");
    }
}
