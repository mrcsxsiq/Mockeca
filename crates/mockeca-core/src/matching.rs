//! Which endpoint a request is (SPEC sections 3 and 4).

use std::{cmp::Reverse, collections::BTreeMap};

use percent_encoding::percent_decode_str;
use regex::Regex;

use crate::{
    json_text,
    project::{Endpoint, Match},
};

/// A request, as far as choosing an endpoint goes.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    pub method: &'a str,
    pub host: &'a str,
    /// Without the query.
    pub path: &'a str,
    pub query: &'a str,
    /// Only needed when [`Matcher::needs_body`] says so.
    pub body: &'a str,
}

/// A path with `:name`, which captures one segment, and `*`, which matches anything.
#[derive(Debug, Clone)]
pub struct PathPattern {
    regex: Regex,
    names: Vec<String>,
    /// For each segment, how much of it is spelled out.
    rank: Vec<u8>,
}

impl PathPattern {
    pub fn new(pattern: &str) -> Self {
        let mut regex = String::from("^");
        let mut names = Vec::new();
        let mut rest = pattern;
        while let Some(at) = rest.find([':', '*']) {
            regex.push_str(&regex::escape(&rest[..at]));
            let after = &rest[at + 1..];
            if rest[at..].starts_with('*') {
                regex.push_str(".*");
                rest = after;
                continue;
            }
            let length = after
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(after.len());
            if length == 0 {
                regex.push(':');
            } else {
                names.push(after[..length].to_owned());
                regex.push_str("([^/]+)");
            }
            rest = &after[length..];
        }
        regex.push_str(&regex::escape(rest));
        regex.push('$');

        let rank = pattern.split('/').map(|segment| {
            if segment.contains('*') {
                0
            } else if segment.contains(':') {
                1
            } else {
                2
            }
        });
        Self {
            regex: Regex::new(&regex).expect("escaped text and fixed groups"),
            names,
            rank: rank.collect(),
        }
    }

    /// The parameters of `path`, when it matches as a whole.
    pub fn matches(&self, path: &str) -> Option<BTreeMap<String, String>> {
        let found = self.regex.captures(path)?;
        let values = self.names.iter().enumerate().map(|(index, name)| {
            let value = found.get(index + 1).map_or("", |group| group.as_str());
            (name.clone(), decoded(value))
        });
        Some(values.collect())
    }
}

/// The endpoint of a request, and what its path says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub params: BTreeMap<String, String>,
}

/// The endpoints of a project, ready to be searched, the most specific first.
#[derive(Debug, Clone, Default)]
pub struct Matcher(Vec<Entry>);

#[derive(Debug, Clone)]
struct Entry {
    id: String,
    method: String,
    host: Option<String>,
    path: PathPattern,
    matching: Match,
}

impl Matcher {
    pub fn new(endpoints: &BTreeMap<String, Endpoint>) -> Self {
        let mut entries: Vec<Entry> = endpoints
            .iter()
            .map(|(id, endpoint)| Entry {
                id: id.clone(),
                method: endpoint.method.clone(),
                host: endpoint.host.clone(),
                path: PathPattern::new(&endpoint.path),
                matching: endpoint.matching.clone(),
            })
            .collect();
        // A stable sort: what is left equal stays in the order of the project.
        entries.sort_by_cached_key(|entry| {
            let conditions = match &entry.matching {
                Match::Path => 0,
                Match::Query { params } => params.len(),
                Match::Body { .. } | Match::Graphql { .. } => 1,
            };
            Reverse((entry.path.rank.clone(), conditions, entry.host.is_some()))
        });
        Self(entries)
    }

    /// Whether choosing the endpoint of this call takes its body.
    pub fn needs_body(&self, method: &str, host: &str, path: &str) -> bool {
        self.candidates(method, host, path)
            .any(|(entry, _)| matches!(entry.matching, Match::Body { .. } | Match::Graphql { .. }))
    }

    pub fn find(&self, call: &Call) -> Option<Found> {
        self.candidates(call.method, call.host, call.path)
            .find(|(entry, _)| satisfies(call, &entry.matching))
            .map(|(entry, params)| Found {
                id: entry.id.clone(),
                params,
            })
    }

    fn candidates<'a>(
        &'a self,
        method: &'a str,
        host: &'a str,
        path: &'a str,
    ) -> impl Iterator<Item = (&'a Entry, BTreeMap<String, String>)> {
        self.0
            .iter()
            .filter(move |entry| {
                entry.method.eq_ignore_ascii_case(method)
                    && entry
                        .host
                        .as_ref()
                        .is_none_or(|known| known.eq_ignore_ascii_case(host))
            })
            .filter_map(move |entry| Some((entry, entry.path.matches(path)?)))
    }
}

/// The parameters of a query, decoded.
pub fn query_params(query: &str) -> impl Iterator<Item = (String, String)> {
    let pairs = query.split('&').filter(|pair| !pair.is_empty());
    pairs.map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let form = |text: &str| decoded(&text.replace('+', " "));
        (form(name), form(value))
    })
}

fn decoded(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

fn satisfies(call: &Call, matching: &Match) -> bool {
    let field = |way: &str, value: &str| {
        json_text::get(call.body, way).is_some_and(|found| json_text::as_text(found) == value)
    };
    match matching {
        Match::Path => true,
        Match::Query { params } => params.iter().all(|(name, value)| {
            query_params(call.query).any(|(known, given)| known == *name && given == *value)
        }),
        Match::Body { field: way, value } => field(way, value),
        Match::Graphql { operation } => field("operationName", operation),
    }
}
