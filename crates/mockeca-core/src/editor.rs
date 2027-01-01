//! What the JSON editor asks of the engine (SPEC section 4). It works on the text, never on
//! parsed objects, so that `8.90` and very large integers stay exactly as they were typed.

use serde::de::IgnoredAny;

use crate::{dynamic, json_text};

/// Deeper than this the indentation stops growing: a hostile body must not fill the memory.
const DEEPEST_INDENT: usize = 64;

/// The line, from 1, where `text` stops being JSON. `None` when it is JSON.
pub fn error_line(text: &str) -> Option<usize> {
    let error = serde_json::from_str::<IgnoredAny>(text).err()?;
    Some(error.line().max(1))
}

/// `text` indented by two spaces. `None` when it is not JSON.
pub fn format(text: &str) -> Option<String> {
    let mut tokens = tokens(text)?.into_iter().peekable();
    let mut result = String::with_capacity(text.len());
    let mut depth: usize = 0;
    let new_line = |result: &mut String, depth: usize| {
        result.push('\n');
        result.push_str(&"  ".repeat(depth.min(DEEPEST_INDENT)));
    };
    while let Some(token) = tokens.next() {
        match token {
            "{" | "[" => {
                result.push_str(token);
                // An empty one stays closed.
                if let Some(close) = tokens.next_if(|&next| next == "}" || next == "]") {
                    result.push_str(close);
                } else {
                    depth += 1;
                    new_line(&mut result, depth);
                }
            }
            "}" | "]" => {
                depth = depth.saturating_sub(1);
                new_line(&mut result, depth);
                result.push_str(token);
            }
            "," => {
                result.push(',');
                new_line(&mut result, depth);
            }
            ":" => result.push_str(": "),
            _ => result.push_str(token),
        }
    }
    Some(result)
}

/// `text` with no space between its parts. `None` when it is not JSON.
pub fn compact(text: &str) -> Option<String> {
    Some(tokens(text)?.concat())
}

/// What a mock with this text would answer, with made up values where a request would give one.
pub fn preview(text: &str) -> String {
    dynamic::sample(text)
}

/// The parts of a JSON text as they are written: punctuation, strings and the other values.
fn tokens(text: &str) -> Option<Vec<&str>> {
    serde_json::from_str::<IgnoredAny>(text).ok()?;
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let end = match byte {
            b' ' | b'\t' | b'\n' | b'\r' => {
                at += 1;
                continue;
            }
            b'{' | b'}' | b'[' | b']' | b',' | b':' => at + 1,
            b'"' => json_text::end_of_string(bytes, at),
            _ => bytes[at..]
                .iter()
                .position(|next| b",:{}[] \t\r\n".contains(next))
                .map_or(bytes.len(), |length| at + length),
        };
        tokens.push(&text[at..end]);
        at = end;
    }
    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPED: &str = r#"{"price":8.90,"id":12345678901234567890,"big":1e400,"name":"A \u0041 { , : }","none":null,"tags":[],"of":{},"list":[1,true]}"#;

    #[test]
    fn formatting_never_changes_a_number_or_a_string() {
        let formatted = r#"{
  "price": 8.90,
  "id": 12345678901234567890,
  "big": 1e400,
  "name": "A \u0041 { , : }",
  "none": null,
  "tags": [],
  "of": {},
  "list": [
    1,
    true
  ]
}"#;

        assert_eq!(format(TYPED).as_deref(), Some(formatted));
        assert_eq!(compact(formatted).as_deref(), Some(TYPED));
        assert_eq!(format(formatted).as_deref(), Some(formatted));
    }

    #[test]
    fn a_value_alone_and_space_around_it_are_json_too() {
        assert_eq!(format("  8.90 \n").as_deref(), Some("8.90"));
        assert_eq!(compact("\r\n[ ]\t").as_deref(), Some("[]"));
    }

    #[test]
    fn what_is_not_json_says_on_which_line() {
        assert_eq!(error_line("{\n  \"a\": 1,\n}"), Some(3));
        assert_eq!(error_line("{} {}"), Some(1));
        assert_eq!(error_line(""), Some(1));
        assert_eq!(error_line("{\"a\": [1]}\n"), None);
        assert_eq!(format("{"), None);
        assert_eq!(compact("a=1"), None);
    }

    #[test]
    fn a_very_deep_text_does_not_grow_without_end() {
        let deep = std::format!("{}{}", "[".repeat(2000), "]".repeat(2000));

        assert!(format(&deep).unwrap().len() < 600_000);
    }

    #[test]
    fn the_preview_fills_in_made_up_values() {
        let text = r#"{"id": "{{path.any}}", "page": "{{query.page}}", "order": "{{body.order}}", "n": "{{count}}", "x": "{{unknown}}", "at": "call {{count}}"}"#;

        assert_eq!(
            preview(text),
            r#"{"id": "1042", "page": "1", "order": 1042, "n": 1, "x": "{{unknown}}", "at": "call 1"}"#
        );
    }
}
