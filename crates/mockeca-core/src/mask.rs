//! Hides secrets in captured data, before it is saved, copied or exported (SPEC section 9).
//! What runs in memory keeps the original, so that the request still works.

use std::collections::HashSet;

use percent_encoding::percent_decode_str;

use crate::{
    json_text::{self, Segment},
    project::{Mock, MockBody},
};

/// What a hidden value becomes.
pub const HIDDEN: &str = "(hidden)";

/// Names of headers, query parameters, form fields and JSON keys that hold secrets.
pub const DEFAULT_NAMES: [&str; 12] = [
    "authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "password",
    "access_token",
    "refresh_token",
    "id_token",
    "client_secret",
    "senha",
    "cpf",
    "cartao",
];

/// Headers whose value is an address, which may carry secrets in its query.
const OF_AN_ADDRESS: [&str; 2] = ["location", "referer"];

/// Headers that describe how the body travelled, not what it says.
const OF_THE_TRANSFER: [&str; 5] = [
    "connection",
    "content-encoding",
    "content-length",
    "date",
    "transfer-encoding",
];

/// The names to hide, compared without case.
#[derive(Debug, Clone)]
pub struct Mask(HashSet<String>);

impl Default for Mask {
    fn default() -> Self {
        Self::with(&[])
    }
}

impl Mask {
    /// The default names and those the user adds.
    pub fn with(names: &[String]) -> Self {
        let added = names.iter().map(String::as_str);
        let names = DEFAULT_NAMES.into_iter().chain(added);
        Self(names.map(str::to_lowercase).collect())
    }

    pub fn hides(&self, name: &str) -> bool {
        self.0.contains(&name.to_lowercase())
    }

    pub fn headers(&self, headers: &[(String, String)]) -> Vec<(String, String)> {
        headers
            .iter()
            .map(|(name, value)| {
                let value = if self.hides(name) {
                    HIDDEN.to_owned()
                } else if OF_AN_ADDRESS
                    .iter()
                    .any(|address| name.eq_ignore_ascii_case(address))
                {
                    self.target(value)
                } else {
                    value.clone()
                };
                (name.clone(), value)
            })
            .collect()
    }

    /// The headers to save: masked, and without those of how the body travelled or that
    /// Mockeca added.
    pub fn kept_headers(&self, headers: &[(String, String)]) -> Vec<(String, String)> {
        let mut headers = self.headers(headers);
        headers.retain(|(name, _)| {
            !OF_THE_TRANSFER
                .iter()
                .chain(&["x-mockeca"])
                .any(|dropped| name.eq_ignore_ascii_case(dropped))
        });
        headers
    }

    /// A path and query, or a whole address.
    pub fn target(&self, target: &str) -> String {
        match target.split_once('?') {
            Some((path, query)) => format!("{path}?{}", self.pairs(query)),
            None => target.to_owned(),
        }
    }

    /// A JSON or form body. Other text has no names to go by and stays as it is.
    pub fn body(&self, body: &str) -> String {
        let hidden =
            |path: &[Segment], _| matches!(path.last(), Some(Segment::Key(key)) if self.hides(key));
        if let Some(spans) = json_text::find(body, hidden) {
            let value = format!("\"{HIDDEN}\"");
            let changes: Vec<_> = spans
                .into_iter()
                .map(|span| (span, value.clone()))
                .collect();
            return json_text::splice(body, &changes);
        }
        let form = body.contains('=') && !body.contains(|c: char| c.is_whitespace() || c == '<');
        if form {
            self.pairs(body)
        } else {
            body.to_owned()
        }
    }

    /// A mock made from a response that was captured, with its secrets hidden. `body` is the
    /// text of the response, already decompressed.
    pub fn mock(
        &self,
        id: &str,
        name: &str,
        status: u16,
        headers: &[(String, String)],
        body: &str,
    ) -> Mock {
        let headers = self.kept_headers(headers);
        Mock {
            id: id.to_owned(),
            name: name.to_owned(),
            status: Some(status),
            delay_ms: 0,
            headers,
            body: Some(MockBody::Text {
                text: self.body(body),
            }),
            failure: None,
        }
    }

    /// `name=value&name=value`.
    fn pairs(&self, pairs: &str) -> String {
        let pairs = pairs.split('&').map(|pair| match pair.split_once('=') {
            Some((name, _)) if self.hides(&decoded(name)) => format!("{name}={HIDDEN}"),
            _ => pair.to_owned(),
        });
        pairs.collect::<Vec<_>>().join("&")
    }
}

fn decoded(name: &str) -> String {
    let name = name.replace('+', " ");
    percent_decode_str(&name).decode_utf8_lossy().into_owned()
}
