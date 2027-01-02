//! An `OpenAPI` 3 description. Each operation is an endpoint, and each of its statuses a
//! response: the examples of the file, or a body made from its schema.

use yaml_rust2::{Yaml, YamlLoader, yaml::Hash};

use super::{Found, ImportError, RESPONSE_LIMIT, hidden, response};
use crate::{editor, mask::Mask, project::Mock};

const METHODS: [&str; 7] = ["get", "put", "post", "delete", "options", "head", "patch"];
/// How far a body made from a schema goes into itself.
const DEPTH: usize = 6;

pub(super) fn read(text: &str, mask: &Mask) -> Result<Found, ImportError> {
    let text = text.trim_start_matches('\u{feff}');
    // JSON is read as YAML too, which does not take tabs: a valid one has none in its texts.
    let json = serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok();
    let spaced = json.then(|| text.replace('\t', " "));
    let documents = YamlLoader::load_from_str(spaced.as_deref().unwrap_or(text))
        .map_err(|_| ImportError::NotOpenApi)?;
    let document = documents.first().ok_or(ImportError::NotOpenApi)?;
    if !text_of(&document["openapi"]).is_some_and(|version| version.starts_with("3.")) {
        return Err(ImportError::NotOpenApi);
    }
    let paths = document["paths"].as_hash().ok_or(ImportError::NotOpenApi)?;
    let everywhere = &document["servers"][0];

    let mut found = Found::default();
    for (path, item) in paths {
        let Some(path) = path.as_str().filter(|path| path.starts_with('/')) else {
            continue;
        };
        let path = pattern(path);
        let item = resolved(document, item);
        for method in METHODS {
            let operation = &item[method];
            if operation.is_badvalue() {
                continue;
            }
            found.requests += 1;
            // An operation or its path may name a server of its own.
            let own = [&operation["servers"][0], &item["servers"][0]];
            let own = own.into_iter().find(|server| !server.is_badvalue());
            let (host, base) = server(own.unwrap_or(everywhere));
            let path = format!("{base}{path}");
            let responses = responses(document, operation, &mut found, mask);
            let method = method.to_ascii_uppercase();
            found
                .item(&method, host.as_deref(), &path)
                .responses
                .extend(responses);
        }
    }
    Ok(found)
}

fn text_of(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(text) | Yaml::Real(text) => Some(text.clone()),
        Yaml::Integer(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The host and the start of the paths of a server.
fn server(server: &Yaml) -> (Option<String>, String) {
    let mut url = server["url"].as_str().unwrap_or_default().to_owned();
    if let Some(variables) = server["variables"].as_hash() {
        for (name, variable) in variables {
            if let (Some(name), Some(value)) = (name.as_str(), text_of(&variable["default"])) {
                url = url.replace(&format!("{{{name}}}"), &value);
            }
        }
    }
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
        None => ("", url.as_str()),
    };
    let host = host.split(':').next().unwrap_or_default();
    let host = (!host.is_empty() && !host.contains('{')).then(|| host.to_ascii_lowercase());
    let base = path.trim_end_matches('/');
    let base = if base.starts_with('/') { base } else { "" };
    (host, pattern(base))
}

/// `/a/{id}` is `/a/:id`.
fn pattern(path: &str) -> String {
    let segments: Vec<String> = path
        .split('/')
        .map(|segment| match segment.split_once('{') {
            Some((_, rest)) => format!(":{}", rest.split('}').next().unwrap_or_default()),
            None => segment.to_owned(),
        })
        .collect();
    segments.join("/")
}

/// What a `$ref` of this file points to, or the value itself.
fn resolved<'a>(document: &'a Yaml, mut value: &'a Yaml) -> &'a Yaml {
    for _ in 0..DEPTH {
        let Some(pointer) = value["$ref"].as_str().and_then(|to| to.strip_prefix("#/")) else {
            return value;
        };
        value = pointer.split('/').fold(document, |from, key| {
            let key = key.replace("~1", "/").replace("~0", "~");
            &from[key.as_str()]
        });
    }
    value
}

fn responses(document: &Yaml, operation: &Yaml, found: &mut Found, mask: &Mask) -> Vec<Mock> {
    let mut responses = Vec::new();
    let Some(statuses) = operation["responses"].as_hash() else {
        return responses;
    };
    for (code, described) in statuses {
        // `2XX` stands for any of them; `default` for none in particular.
        let Some(status) = text_of(code)
            .and_then(|code| {
                code.to_ascii_uppercase()
                    .replace("XX", "00")
                    .parse::<u16>()
                    .ok()
            })
            .filter(|status| (100..600).contains(status))
        else {
            continue;
        };
        let described = resolved(document, described);
        let media = media(&described["content"]);
        let kind = media.map(|(kind, _)| kind);
        let bodies = media.map_or_else(|| vec![(None, None)], |(_, media)| bodies(document, media));
        for (name, body) in bodies {
            if responses.len() >= RESPONSE_LIMIT {
                found.skipped += 1;
                continue;
            }
            let headers: Vec<(String, String)> = kind
                .iter()
                .map(|kind| ("Content-Type".to_owned(), (*kind).to_owned()))
                .collect();
            let (headers, body) = hidden(found, mask, &headers, body.as_deref());
            let name = name.map_or_else(|| status.to_string(), |name| format!("{status} {name}"));
            responses.push(Mock {
                headers,
                body,
                ..response(name, status)
            });
        }
    }
    responses
}

/// The media type of JSON, or else the first one.
fn media(content: &Yaml) -> Option<(&str, &Yaml)> {
    let all: Vec<(&str, &Yaml)> = content
        .as_hash()?
        .iter()
        .filter_map(|(kind, media)| Some((kind.as_str()?, media)))
        .collect();
    let json = all.iter().find(|(kind, _)| kind.contains("json"));
    json.or_else(|| all.first()).copied()
}

/// The bodies of a media type, each with the name of its example.
fn bodies(document: &Yaml, media: &Yaml) -> Vec<(Option<String>, Option<String>)> {
    if !media["example"].is_badvalue() {
        return vec![(None, Some(written(&media["example"])))];
    }
    if let Some(examples) = media["examples"].as_hash() {
        let named: Vec<_> = examples
            .iter()
            .filter_map(|(name, example)| {
                let value = &resolved(document, example)["value"];
                (!value.is_badvalue()).then(|| (text_of(name), Some(written(value))))
            })
            .collect();
        if !named.is_empty() {
            return named;
        }
    }
    let schema = &media["schema"];
    let body = (!schema.is_badvalue()).then(|| written(&sample(document, schema, 0)));
    vec![(None, body)]
}

/// An example as a body: a text as it is, anything else as indented JSON.
fn written(value: &Yaml) -> String {
    if let Yaml::String(text) = value {
        return text.clone();
    }
    let mut json = String::new();
    write(value, &mut json, 0);
    editor::format(&json).unwrap_or(json)
}

/// Writes JSON with the keys in the order of the file.
fn write(value: &Yaml, into: &mut String, depth: usize) {
    // A file can nest without end.
    if depth > 64 {
        into.push_str("null");
        return;
    }
    match value {
        Yaml::Hash(hash) => {
            into.push('{');
            for (place, (key, value)) in hash.iter().enumerate() {
                if place > 0 {
                    into.push(',');
                }
                quoted(&text_of(key).unwrap_or_default(), into);
                into.push(':');
                write(value, into, depth + 1);
            }
            into.push('}');
        }
        Yaml::Array(items) => {
            into.push('[');
            for (place, item) in items.iter().enumerate() {
                if place > 0 {
                    into.push(',');
                }
                write(item, into, depth + 1);
            }
            into.push(']');
        }
        Yaml::String(text) => quoted(text, into),
        Yaml::Integer(number) => into.push_str(&number.to_string()),
        // As it was written, when that is a number of JSON too.
        Yaml::Real(number) if serde_json::from_str::<serde_json::Number>(number).is_ok() => {
            into.push_str(number);
        }
        Yaml::Boolean(value) => into.push_str(if *value { "true" } else { "false" }),
        _ => into.push_str("null"),
    }
}

fn quoted(text: &str, into: &mut String) {
    into.push_str(&serde_json::Value::from(text).to_string());
}

/// A value that the schema accepts.
fn sample(document: &Yaml, schema: &Yaml, depth: usize) -> Yaml {
    if depth > DEPTH {
        return Yaml::Null;
    }
    let schema = resolved(document, schema);
    for given in ["example", "const", "default"] {
        if !schema[given].is_badvalue() {
            return schema[given].clone();
        }
    }
    if !schema["enum"][0].is_badvalue() {
        return schema["enum"][0].clone();
    }
    if let Some(parts) = schema["allOf"].as_vec() {
        let mut all = Hash::new();
        for part in parts {
            if let Yaml::Hash(part) = sample(document, part, depth + 1) {
                all.extend(part);
            }
        }
        return Yaml::Hash(all);
    }
    if let Some(first) = ["oneOf", "anyOf"]
        .iter()
        .find_map(|key| schema[*key].as_vec()?.first())
    {
        return sample(document, first, depth + 1);
    }
    // A list of types says which the value can be.
    let kind = schema["type"].as_str().or_else(|| {
        let kinds = schema["type"].as_vec()?;
        kinds
            .iter()
            .filter_map(Yaml::as_str)
            .find(|kind| *kind != "null")
    });
    match kind {
        Some("array") => Yaml::Array(vec![sample(document, &schema["items"], depth + 1)]),
        Some("string") => Yaml::String(text_sample(schema["format"].as_str()).to_owned()),
        Some("integer" | "number") => match &schema["minimum"] {
            least @ (Yaml::Integer(_) | Yaml::Real(_)) => least.clone(),
            _ => Yaml::Integer(0),
        },
        Some("boolean") => Yaml::Boolean(true),
        _ => match schema["properties"].as_hash() {
            Some(properties) => Yaml::Hash(
                properties
                    .iter()
                    // What is only sent to the server is not part of an answer.
                    .filter(|(_, property)| {
                        resolved(document, property)["writeOnly"].as_bool() != Some(true)
                    })
                    .map(|(name, property)| (name.clone(), sample(document, property, depth + 1)))
                    .collect(),
            ),
            None if kind == Some("object") => Yaml::Hash(Hash::new()),
            None => Yaml::Null,
        },
    }
}

fn text_sample(format: Option<&str>) -> &'static str {
    match format {
        Some("date-time") => "2027-01-01T00:00:00Z",
        Some("date") => "2027-01-01",
        Some("uuid") => "00000000-0000-0000-0000-000000000000",
        Some("email") => "name@example.com",
        Some("uri") => "https://example.com",
        _ => "string",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::MockBody;

    const DESCRIPTION: &str = include_str!("../../../../fixtures/import/openapi.yaml");

    fn body(mock: &Mock) -> &str {
        match &mock.body {
            Some(MockBody::Text { text }) => text,
            _ => "",
        }
    }

    #[test]
    fn each_operation_is_an_endpoint_with_a_response_for_each_status() {
        let found = read(DESCRIPTION, &Mask::default()).unwrap();

        let items: Vec<_> = found
            .items
            .iter()
            .map(|item| {
                let statuses: Vec<_> = item
                    .responses
                    .iter()
                    .map(|mock| mock.name.as_str())
                    .collect();
                (item.method.as_str(), item.path.as_str(), statuses)
            })
            .collect();
        assert_eq!(
            items,
            [
                ("GET", "/v1/orders", vec!["200", "401"]),
                ("POST", "/v1/payments", vec!["201 card", "201 pix", "422"]),
                ("GET", "/v1/stores/:id", vec!["200"]),
            ]
        );
        assert_eq!(found.items[0].host.as_deref(), Some("api.example.com"));
        assert_eq!(found.requests, 3);
    }

    #[test]
    fn bodies_are_the_examples_or_made_from_the_schema_in_its_order() {
        let found = read(DESCRIPTION, &Mask::default()).unwrap();

        let orders = &found.items[0].responses;
        assert_eq!(
            editor::compact(body(&orders[0])).unwrap(),
            r#"[{"id":1,"status":"open","placed_at":"2027-01-01T00:00:00Z","total":12.50}]"#
        );
        assert_eq!(orders[1].body, None);
        let payments = &found.items[1].responses;
        assert_eq!(
            editor::compact(body(&payments[0])).unwrap(),
            r#"{"method":"card","access_token":"(hidden)"}"#
        );
        assert_eq!(body(&payments[2]), "not valid");
        assert_eq!(found.tokens, 1);
    }

    #[test]
    fn json_is_read_too_and_other_files_are_refused() {
        let json = "{\n\t\"openapi\": \"3.1.0\",\n\t\"paths\": {\"/a\": {\"get\": {}}}\n}";
        let found = read(json, &Mask::default()).unwrap();
        assert_eq!(found.items[0].path, "/a");
        assert_eq!(found.items[0].host, None);

        let error = |text: &str| read(text, &Mask::default()).unwrap_err();
        assert_eq!(error("swagger: '2.0'\npaths: {}"), ImportError::NotOpenApi);
        assert_eq!(error("a: b: c"), ImportError::NotOpenApi);
        assert_eq!(error(""), ImportError::NotOpenApi);
    }
}
