//! The values that a mock fills in on every call, such as `{{uuid}}` (SPEC section 4).

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{facts::Facts, json_text, matching::query_params};

const FIRST_NAMES: [&str; 16] = [
    "Ada", "Bruno", "Carmen", "Daniel", "Elena", "Felix", "Grace", "Hugo", "Irene", "Jonas",
    "Kira", "Lucas", "Marta", "Nadia", "Oscar", "Paula",
];
const LAST_NAMES: [&str; 16] = [
    "Almeida", "Becker", "Costa", "Dubois", "Evans", "Fischer", "Garcia", "Haddad", "Ivanov",
    "Jensen", "Kowalski", "Lopez", "Moreau", "Novak", "Okafor", "Rossi",
];

/// A value that a token stands for.
enum Value {
    /// A piece of JSON, such as a number or a field of the request.
    Json(String),
    Text(String),
}

impl Value {
    fn as_json(&self) -> String {
        match self {
            Self::Json(json) => json.clone(),
            Self::Text(text) => quoted(text),
        }
    }

    fn as_text(&self) -> String {
        match self {
            Self::Json(json) => json_text::as_text(json),
            Self::Text(text) => text.clone(),
        }
    }
}

/// Whether filling in `text` takes the body of the request.
pub fn uses_body(text: &str) -> bool {
    text.contains("{{body.")
}

/// A body. In JSON, a token that is a whole string keeps the type of its value, and one inside
/// a longer string stays text. Nothing else of the body changes.
pub fn body(text: &str, facts: &Facts) -> String {
    filled(text, Some(facts))
}

/// A body as it could look, for the editor: made up values stand where a request gives one.
pub fn sample(text: &str) -> String {
    filled(text, None)
}

fn filled(text: &str, request: Option<&Facts>) -> String {
    if !text.contains("{{") {
        return text.to_owned();
    }
    let now = OffsetDateTime::now_utc();
    let Some(strings) = json_text::find(text, |_, first| first == b'"') else {
        return replaced(text, request, now, str::to_owned);
    };
    let whole: Vec<_> = strings
        .into_iter()
        .filter_map(|span| {
            let string = json_text::as_text(&text[span.clone()]);
            let token = string.strip_prefix("{{")?.strip_suffix("}}")?;
            let value = value(token, request, now)?;
            Some((span, value.as_json()))
        })
        .collect();
    let text = json_text::splice(text, &whole);
    // What is left is inside longer strings.
    replaced(&text, request, now, |value| {
        let quoted = quoted(value);
        quoted[1..quoted.len() - 1].to_owned()
    })
}

/// A header, where everything is text.
pub fn header(text: &str, facts: &Facts) -> String {
    replaced(text, Some(facts), OffsetDateTime::now_utc(), str::to_owned)
}

/// `text` with its tokens replaced. One that is not known stays as it is written.
fn replaced(
    text: &str,
    request: Option<&Facts>,
    now: OffsetDateTime,
    escape: impl Fn(&str) -> String,
) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let (before, from) = rest.split_at(open);
        result.push_str(before);
        let found = from[2..].find("}}").and_then(|close| {
            let value = value(&from[2..close + 2], request, now)?;
            Some((value, close + 4))
        });
        match found {
            Some((value, length)) => {
                result.push_str(&escape(&value.as_text()));
                rest = &from[length..];
            }
            None => {
                result.push_str("{{");
                rest = &from[2..];
            }
        }
    }
    result.push_str(rest);
    result
}

fn value(token: &str, request: Option<&Facts>, now: OffsetDateTime) -> Option<Value> {
    let token = token.trim();
    let text = |value: String| Some(Value::Text(value));
    match token {
        "now" => return text(now.replace_nanosecond(0).ok()?.format(&Rfc3339).ok()?),
        "today" => return text(now.date().to_string()),
        "uuid" => return text(uuid()),
        "name" => {
            let first = FIRST_NAMES[below(FIRST_NAMES.len())];
            let last = LAST_NAMES[below(LAST_NAMES.len())];
            return text(format!("{first} {last}"));
        }
        "count" => {
            let call = request.map_or(1, |facts| facts.call);
            return Some(Value::Json(call.to_string()));
        }
        _ => {}
    }
    if let Some(range) = token.strip_prefix("number ") {
        let mut ends = range.split_whitespace().map(str::parse::<i64>);
        let (Some(Ok(low)), Some(Ok(high)), None) = (ends.next(), ends.next(), ends.next()) else {
            return None;
        };
        return Some(Value::Json(number(low, high).to_string()));
    }
    let (source, name) = token.split_once('.')?;
    let Some(facts) = request else {
        return match source {
            "path" => text("1042".to_owned()),
            "query" => text("1".to_owned()),
            "body" => Some(Value::Json("1042".to_owned())),
            _ => None,
        };
    };
    match source {
        "path" => text(facts.params.get(name)?.clone()),
        "query" => {
            let mut params = query_params(&facts.query);
            text(params.find(|(known, _)| known == name)?.1)
        }
        "body" => {
            let field = json_text::get(&facts.body, name)?;
            Some(Value::Json(field.to_owned()))
        }
        _ => None,
    }
}

/// A JSON string.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

fn random() -> u64 {
    let mut bytes = [0; 8];
    // Without randomness from the system there is nothing better to offer than zero.
    let _ = getrandom::fill(&mut bytes);
    u64::from_le_bytes(bytes)
}

/// A number from 0 to `count`, not including it.
pub fn below(count: usize) -> usize {
    let count = u64::try_from(count.max(1)).unwrap_or(1);
    usize::try_from(random() % count).unwrap_or_default()
}

/// An integer from one end to the other, both included.
fn number(low: i64, high: i64) -> i64 {
    let (low, high) = (low.min(high), low.max(high));
    let width = u128::from(high.abs_diff(low)) + 1;
    let step = u128::from(random()) % width;
    i64::try_from(i128::from(low) + step as i128).unwrap_or(low)
}

/// A random UUID, version 4.
fn uuid() -> String {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&random().to_le_bytes());
    bytes[8..].copy_from_slice(&random().to_le_bytes());
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn facts() -> Facts {
        Facts {
            params: BTreeMap::from([("id".to_owned(), "1042".to_owned())]),
            query: "page=2&q=green+tea".to_owned(),
            body: r#"{"order": 9007199254740993, "items": [{"id": "a\"b"}], "paid": true}"#
                .to_owned(),
            call: 3,
            ..Facts::default()
        }
    }

    fn filled(text: &str) -> String {
        body(text, &facts())
    }

    #[test]
    fn a_whole_string_keeps_the_type_and_a_longer_one_stays_text() {
        assert_eq!(filled(r#"{"n": "{{count}}"}"#), r#"{"n": 3}"#);
        assert_eq!(filled(r#"{"n": "call {{count}}"}"#), r#"{"n": "call 3"}"#);
        assert_eq!(
            filled(r#"["{{body.order}}", "{{body.paid}}", "{{body.items}}"]"#),
            r#"[9007199254740993, true, [{"id": "a\"b"}]]"#
        );
        assert_eq!(
            filled(r#"{"{{query.q}}": "{{path.id}}", "at": "id {{body.items.0.id}}"}"#),
            r#"{"green tea": "1042", "at": "id a\"b"}"#
        );
    }

    #[test]
    fn the_rest_of_the_body_is_left_byte_for_byte() {
        let text = "{ \"price\" : 8.90,\n  \"page\": \"{{query.page}}\" }\n";

        assert_eq!(filled(text), "{ \"price\" : 8.90,\n  \"page\": \"2\" }\n");
    }

    #[test]
    fn a_token_that_is_not_known_stays_as_written() {
        let text = r#"{"a": "{{path.other}}", "b": "{{ user }}", "c": "{{", "d": "{{number 1}}"}"#;

        assert_eq!(filled(text), text);
        assert_eq!(filled("<p>{{count}} {{x}}</p> {{"), "<p>3 {{x}}</p> {{");
        assert_eq!(header("Order {{path.id}}", &facts()), "Order 1042");
    }

    #[test]
    fn random_values_have_the_right_shape() {
        for _ in 0..200 {
            let number: i64 = filled("{{number 5 7}}").parse().unwrap();
            assert!((5..=7).contains(&number), "{number}");
        }
        assert_eq!(filled("{{number 4 4}}"), "4");
        let uuid = filled("{{uuid}}");
        assert_eq!(uuid.len(), 36);
        assert_eq!(&uuid[14..15], "4");
        assert_ne!(uuid, filled("{{uuid}}"));
        assert!(filled("{{name}}").contains(' '));
    }

    #[test]
    fn dates_are_iso_8601() {
        let now = filled("{{now}}");
        let today = filled("{{today}}");

        assert_eq!(now.len(), "2027-01-01T00:00:00Z".len(), "{now}");
        assert!(
            now.ends_with('Z') && now.starts_with(&today),
            "{now} {today}"
        );
    }
}
