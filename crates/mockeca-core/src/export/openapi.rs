//! The endpoints of a project as `OpenAPI` 3 in JSON, each response an example.

use std::{collections::BTreeMap, path::Path};

use hudsucker::hyper::StatusCode;
use serde::Serialize;
use serde_json::value::RawValue;

use super::{ExportError, Include, har::date, host_of, recorded};
use crate::{
    mask::Mask,
    project::{Endpoint, MockBody, Project},
};

#[derive(Serialize)]
struct Description {
    openapi: &'static str,
    info: Info,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    servers: Vec<Server>,
    paths: BTreeMap<String, BTreeMap<String, Operation>>,
}

#[derive(Serialize)]
struct Info {
    title: String,
    version: &'static str,
}

#[derive(Serialize)]
struct Server {
    url: String,
}

#[derive(Default, Serialize)]
struct Operation {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    servers: Vec<Server>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parameters: Vec<Parameter>,
    responses: BTreeMap<String, Answer>,
}

#[derive(Serialize)]
struct Parameter {
    name: String,
    #[serde(rename = "in")]
    place: &'static str,
    required: bool,
    schema: Schema,
}

#[derive(Serialize)]
struct Schema {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Default, Serialize)]
struct Answer {
    description: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    content: BTreeMap<String, Media>,
}

#[derive(Default, Serialize)]
struct Media {
    examples: BTreeMap<String, Example>,
}

#[derive(Serialize)]
struct Example {
    value: Box<RawValue>,
}

/// A response to write as an example.
struct Seen {
    name: String,
    status: u16,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

/// The document and how many endpoints it has.
pub(super) fn document(
    project: &Project,
    folder: &Path,
    include: Include,
    mask: &Mask,
    title: &str,
) -> Result<(Vec<u8>, usize), ExportError> {
    if project.endpoints.is_empty() {
        return Err(ExportError::NoEndpoints);
    }
    let mut hosts: Vec<&str> = project
        .endpoints
        .values()
        .filter_map(|endpoint| host_of(project, endpoint))
        .collect();
    hosts.sort_unstable();
    hosts.dedup();

    let mut paths: BTreeMap<String, BTreeMap<String, Operation>> = BTreeMap::new();
    for (id, endpoint) in &project.endpoints {
        let (path, names) = template(&endpoint.path);
        let method = endpoint.method.to_ascii_lowercase();
        let operation = paths.entry(path).or_default().entry(method).or_default();
        if operation.parameters.is_empty() {
            operation.parameters = names.into_iter().map(parameter).collect();
        }
        // With more than one server, each operation says which is its own.
        if let Some(host) = host_of(project, endpoint).filter(|_| hosts.len() > 1)
            && operation.servers.is_empty()
        {
            operation.servers = vec![server(host)];
        }
        for seen in responses(endpoint, folder, id, include, mask) {
            add(operation, seen);
        }
    }
    for operation in paths.values_mut().flat_map(BTreeMap::values_mut) {
        // A description needs a response for each operation.
        if operation.responses.is_empty() {
            let answer = Answer {
                description: "No example".to_owned(),
                content: BTreeMap::new(),
            };
            operation.responses.insert("default".to_owned(), answer);
        }
    }

    let description = Description {
        openapi: "3.0.3",
        info: Info {
            title: title.to_owned(),
            version: "1",
        },
        servers: hosts.into_iter().map(server).collect(),
        paths,
    };
    let bytes = serde_json::to_vec_pretty(&description).map_err(std::io::Error::from)?;
    Ok((bytes, project.endpoints.len()))
}

fn server(host: &str) -> Server {
    Server {
        url: format!("https://{host}"),
    }
}

/// `/a/:id` is `/a/{id}`, and `*` a parameter of its own. Returns the names too.
fn template(path: &str) -> (String, Vec<String>) {
    let mut names = Vec::new();
    let segments: Vec<String> = path
        .split('/')
        .map(|segment| {
            let name = match segment {
                "*" if names.contains(&"rest".to_owned()) => format!("rest{}", names.len() + 1),
                "*" => "rest".to_owned(),
                _ => match segment.strip_prefix(':') {
                    Some(name) => name.to_owned(),
                    None => return segment.to_owned(),
                },
            };
            names.push(name.clone());
            format!("{{{name}}}")
        })
        .collect();
    (segments.join("/"), names)
}

fn parameter(name: String) -> Parameter {
    Parameter {
        name,
        place: "path",
        required: true,
        schema: Schema { kind: "string" },
    }
}

/// The mocks of an endpoint and then what was recorded, hidden.
fn responses(
    endpoint: &Endpoint,
    folder: &Path,
    id: &str,
    include: Include,
    mask: &Mask,
) -> Vec<Seen> {
    let mut seen = Vec::new();
    if include.mocks {
        // A failure is no response, so it has no place in a description.
        for mock in endpoint.mocks.iter().filter(|mock| mock.failure.is_none()) {
            seen.push(Seen {
                name: mock.name.clone(),
                status: mock.status.unwrap_or(200),
                headers: mask.headers(&mock.headers),
                body: match &mock.body {
                    Some(MockBody::Text { text }) => Some(mask.body(text)),
                    Some(MockBody::File { .. }) | None => None,
                },
            });
        }
    }
    if include.recordings {
        for recording in recorded(folder, id, mask) {
            seen.push(Seen {
                name: format!("Recorded {}", date(recording.recorded_at_ms)),
                status: recording.status,
                headers: recording.headers,
                body: recording.body,
            });
        }
    }
    seen
}

fn add(operation: &mut Operation, seen: Seen) {
    let reason = StatusCode::from_u16(seen.status)
        .ok()
        .and_then(|status| status.canonical_reason());
    let answer = operation
        .responses
        .entry(seen.status.to_string())
        .or_insert_with(|| Answer {
            description: reason.unwrap_or("Response").to_owned(),
            content: BTreeMap::new(),
        });
    let Some(body) = seen.body else {
        return;
    };
    let json = serde_json::from_str::<Box<RawValue>>(&body);
    let kind = seen
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .and_then(|(_, value)| value.split(';').next())
        .map_or_else(
            || {
                if json.is_ok() {
                    "application/json"
                } else {
                    "text/plain"
                }
            },
            str::trim,
        );
    let examples = &mut answer.content.entry(kind.to_owned()).or_default().examples;
    let text = || serde_json::value::to_raw_value(&body);
    let Ok(value) = json.or_else(|_| text()) else {
        return;
    };
    // A recording that became a mock is there once.
    if examples
        .values()
        .any(|example| example.value.get() == value.get())
    {
        return;
    }
    let mut name = seen.name.clone();
    let mut number = 2;
    while examples.contains_key(&name) {
        name = format!("{} ({number})", seen.name);
        number += 1;
    }
    examples.insert(name, Example { value });
}
