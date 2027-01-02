//! A Postman collection. Each request is an endpoint, and its saved examples are responses of
//! it. The variables of the collection are filled into addresses and bodies.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use super::{Found, ImportError, RESPONSE_LIMIT, hidden, response};
use crate::{mask::Mask, project::Mock};

#[derive(Deserialize)]
struct Collection {
    info: Info,
    item: Vec<Node>,
    #[serde(default)]
    variable: Vec<Pair>,
}

#[derive(Deserialize)]
struct Info {
    schema: String,
}

#[derive(Deserialize)]
struct Pair {
    key: Option<String>,
    #[serde(default)]
    value: Value,
}

/// A folder or a request.
#[derive(Deserialize)]
struct Node {
    #[serde(default)]
    item: Vec<Node>,
    request: Option<Value>,
    #[serde(default)]
    response: Vec<Example>,
}

#[derive(Deserialize)]
struct Example {
    name: Option<String>,
    code: Option<u16>,
    #[serde(default)]
    header: Value,
    body: Option<String>,
}

pub(super) fn read(text: &str, mask: &Mask) -> Result<Found, ImportError> {
    let text = text.trim_start_matches('\u{feff}');
    let collection: Collection = serde_json::from_str(text).map_err(|_| ImportError::NotPostman)?;
    if !collection.info.schema.contains("/collection/v2") {
        return Err(ImportError::NotPostman);
    }
    let variables = collection
        .variable
        .into_iter()
        .filter_map(|pair| {
            let value = match pair.value {
                Value::String(value) => value,
                Value::Null => return None,
                other => other.to_string(),
            };
            Some((pair.key?, value))
        })
        .collect();
    let mut found = Found::default();
    // Without recursion: a deep file must not end the process.
    let mut left: Vec<Node> = collection.item.into_iter().rev().collect();
    while let Some(node) = left.pop() {
        left.extend(node.item.into_iter().rev());
        if let Some(request) = node.request {
            add(&mut found, &request, node.response, &variables, mask);
        }
    }
    Ok(found)
}

fn add(
    found: &mut Found,
    request: &Value,
    examples: Vec<Example>,
    variables: &HashMap<String, String>,
    mask: &Mask,
) {
    // A request can be written as its address alone.
    let (method, url) = match request {
        Value::String(url) => ("GET", Some(url.as_str())),
        request => (
            request["method"].as_str().unwrap_or("GET"),
            request["url"]
                .as_str()
                .or_else(|| request["url"]["raw"].as_str()),
        ),
    };
    let Some((host, path)) = url.and_then(|url| place(&filled(url, variables))) else {
        return;
    };
    found.requests += 1;

    let mut responses: Vec<Mock> = Vec::new();
    for example in examples {
        if responses.len() >= RESPONSE_LIMIT {
            found.skipped += 1;
            continue;
        }
        let status = example.code.filter(|code| (100..600).contains(code));
        let status = status.unwrap_or(200);
        let body = example.body.map(|body| filled(&body, variables));
        let (headers, body) = hidden(found, mask, &headers(&example.header), body.as_deref());
        let name = example.name.filter(|name| !name.trim().is_empty());
        let name = name.unwrap_or_else(|| status.to_string());
        responses.push(Mock {
            headers,
            body,
            ..response(name, status)
        });
    }

    let method = method.to_ascii_uppercase();
    let item = found.item(&method, host.as_deref(), &path);
    item.responses.extend(responses);
    item.responses.truncate(RESPONSE_LIMIT);
}

/// The headers of an example, which are a list of keys and values.
fn headers(header: &Value) -> Vec<(String, String)> {
    let Some(list) = header.as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|pair| {
            let name = pair["key"].as_str()?;
            Some((name.to_owned(), pair["value"].as_str()?.to_owned()))
        })
        .collect()
}

/// The text with `{{name}}` replaced by the variables there are.
fn filled(text: &str, variables: &HashMap<String, String>) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let Some(length) = rest[start..].find("}}") else {
            break;
        };
        let end = start + length + 2;
        result.push_str(&rest[..start]);
        match variables.get(&rest[start + 2..end - 2]) {
            Some(value) => result.push_str(value),
            None => result.push_str(&rest[start..end]),
        }
        rest = &rest[end..];
    }
    result.push_str(rest);
    result
}

/// The host and path of an address. A variable with no value leaves the host out, or is a
/// segment of the path.
fn place(url: &str) -> Option<(Option<String>, String)> {
    let url = url.trim();
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = if url.starts_with('/') {
        ("", url)
    } else {
        let rest = match url.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => rest,
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
            // A variable that stands for a whole address has no scheme to take.
            Some((scheme, _)) if !scheme.starts_with("{{") => return None,
            _ => url,
        };
        rest.split_at(rest.find('/').unwrap_or(rest.len()))
    };
    let host = host.rsplit('@').next().unwrap_or_default();
    // The port is not part of the host. One of IPv6 keeps its brackets.
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    };
    let host = (!host.is_empty() && !host.contains("{{")).then(|| host.to_ascii_lowercase());
    let segments: Vec<String> = path
        .split('/')
        .map(|segment| match segment.split_once("{{") {
            Some((_, rest)) => format!(":{}", rest.split("}}").next().unwrap_or_default()),
            None => segment.to_owned(),
        })
        .collect();
    let path = segments.join("/");
    let path = if path.is_empty() {
        "/".to_owned()
    } else {
        path
    };
    Some((host, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::MockBody;

    const COLLECTION: &str =
        include_str!("../../../../fixtures/import/collection.postman_collection.json");

    #[test]
    fn each_request_is_an_endpoint_with_its_examples_and_variables_filled() {
        let found = read(COLLECTION, &Mask::default()).unwrap();

        let items: Vec<_> = found
            .items
            .iter()
            .map(|item| {
                let host = item.host.as_deref();
                (
                    item.method.as_str(),
                    host,
                    item.path.as_str(),
                    item.responses.len(),
                )
            })
            .collect();
        let api = Some("api.example.com");
        assert_eq!(
            items,
            [
                ("GET", api, "/v1/orders", 2),
                ("GET", api, "/v1/stores/:storeId", 1),
                ("DELETE", None, "/addresses/:id", 0),
            ]
        );
        let first = &found.items[0].responses[0];
        assert_eq!(
            (first.name.as_str(), first.status),
            ("Two orders", Some(200))
        );
        assert_eq!(
            first.body,
            Some(MockBody::Text {
                text: r#"[{"store":"Corner Market","password":"(hidden)"}]"#.to_owned()
            })
        );
        assert_eq!((found.requests, found.tokens, found.cookies), (3, 1, 1));
        assert!(!format!("{found:?}").contains("secret-"));
    }

    #[test]
    fn other_files_are_refused() {
        let error = |text: &str| read(text, &Mask::default()).unwrap_err();

        assert_eq!(error("{}"), ImportError::NotPostman);
        let older = r#"{"info":{"schema":"/collection/v1.0.0/"},"item":[]}"#;
        assert_eq!(error(older), ImportError::NotPostman);
    }

    #[test]
    fn addresses_are_read_however_they_are_written() {
        let of = |url: &str| place(url).map(|(host, path)| (host.unwrap_or_default(), path));

        assert_eq!(
            of("example.com:8443/a?b=1"),
            Some(("example.com".into(), "/a".into()))
        );
        assert_eq!(
            of("http://user@Example.com"),
            Some(("example.com".into(), "/".into()))
        );
        assert_eq!(
            of("{{base}}/a/{{id}}"),
            Some((String::new(), "/a/:id".into()))
        );
        assert_eq!(of("/a"), Some((String::new(), "/a".into())));
        assert_eq!(of("ftp://example.com/a"), None);
    }
}
