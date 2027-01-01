//! The lines that `mockeca run` prints.
//!
//! The terminal may well be a log that is kept, so a query string, where tokens often travel,
//! is never printed.

use std::collections::HashMap;

use mockeca_core::proxy::Event;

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
            // The command line sets no breakpoint, the steps are for the log screen, and the
            // line of an answer does not wait for its end.
            // The command line is never open to the network, so no device asks it.
            Event::Held { .. }
            | Event::GaveUp { .. }
            | Event::Log { .. }
            | Event::Done { .. }
            | Event::DeviceAsks { .. } => None,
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
}
