//! Finds values in a JSON text without turning it into objects, so that whoever changes one
//! leaves every other byte as it was: `8.90` stays `8.90`, large integers keep their digits.

use std::ops::Range;

use serde::de::IgnoredAny;

/// One step on the way to a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Key(String),
    Index(usize),
}

/// Where the values that `wanted` chooses are, in order. It is asked about each value with the
/// way to it and its first byte; the inside of a chosen value is not looked at again.
///
/// `None` when the text is not JSON.
pub fn find(
    text: &str,
    mut wanted: impl FnMut(&[Segment], u8) -> bool,
) -> Option<Vec<Range<usize>>> {
    serde_json::from_str::<IgnoredAny>(text).ok()?;

    // The text is valid from here on. No recursion: a deep text must not end the process.
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut chosen: Option<(usize, usize)> = None;
    let mut path: Vec<Segment> = Vec::new();
    let mut objects: Vec<bool> = Vec::new();
    let mut key_next = false;
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let mut ended = false;
        match byte {
            b' ' | b'\t' | b'\n' | b'\r' | b':' => at += 1,
            b',' => {
                match path.last_mut() {
                    Some(Segment::Index(index)) if objects.last() == Some(&false) => *index += 1,
                    _ => {}
                }
                key_next = objects.last() == Some(&true);
                at += 1;
            }
            b'}' | b']' => {
                if objects.pop() == Some(false) {
                    path.pop();
                }
                key_next = false;
                at += 1;
                ended = true;
            }
            b'"' if key_next => {
                let end = end_of_string(bytes, at);
                let key = serde_json::from_str(&text[at..end]).ok()?;
                path.push(Segment::Key(key));
                key_next = false;
                at = end;
            }
            _ => {
                if chosen.is_none() && wanted(&path, byte) {
                    chosen = Some((at, objects.len()));
                }
                match byte {
                    b'{' => {
                        objects.push(true);
                        key_next = true;
                        at += 1;
                    }
                    b'[' => {
                        objects.push(false);
                        path.push(Segment::Index(0));
                        at += 1;
                    }
                    b'"' => {
                        at = end_of_string(bytes, at);
                        ended = true;
                    }
                    _ => {
                        while bytes
                            .get(at)
                            .is_some_and(|next| !b",}] \t\r\n".contains(next))
                        {
                            at += 1;
                        }
                        ended = true;
                    }
                }
            }
        }
        if ended {
            if let Some((start, depth)) = chosen
                && depth == objects.len()
            {
                found.push(start..at);
                chosen = None;
            }
            // The key that led to this value is spent.
            if objects.last() == Some(&true) {
                path.pop();
            }
        }
    }
    Some(found)
}

/// The value at a dotted way such as `items.0.price`, as it is written. A repeated key counts
/// the last time, as most parsers have it.
pub fn get<'a>(text: &'a str, way: &str) -> Option<&'a str> {
    let span = span_of(text, way)?;
    Some(&text[span])
}

/// Where the value at a dotted way is.
pub fn span_of(text: &str, way: &str) -> Option<Range<usize>> {
    let parts: Vec<&str> = way.split('.').collect();
    let leads = |path: &[Segment], _| {
        path.len() == parts.len()
            && path
                .iter()
                .zip(&parts)
                .all(|(segment, part)| match segment {
                    Segment::Key(key) => key == part,
                    Segment::Index(index) => part.parse() == Ok(*index),
                })
    };
    find(text, leads)?.pop()
}

/// A value as text: what a string says, or the value as written.
pub fn as_text(value: &str) -> String {
    serde_json::from_str(value).unwrap_or_else(|_| value.to_owned())
}

/// `text` with each of `changes` in place of its span. The spans are in order.
pub fn splice(text: &str, changes: &[(Range<usize>, String)]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut copied = 0;
    for (span, value) in changes {
        result.push_str(&text[copied..span.start]);
        result.push_str(value);
        copied = span.end;
    }
    result.push_str(&text[copied..]);
    result
}

/// The byte after the quote that closes the string that opens at `start`.
pub fn end_of_string(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(text: &str, wanted: impl FnMut(&[Segment], u8) -> bool) -> Vec<&str> {
        let spans = find(text, wanted).unwrap();
        spans.into_iter().map(|span| &text[span]).collect()
    }

    fn key(name: &str) -> impl FnMut(&[Segment], u8) -> bool {
        let name = Segment::Key(name.to_owned());
        move |path, _| path.last() == Some(&name)
    }

    #[test]
    fn values_are_found_by_their_way_at_any_depth() {
        let text = r#" {"a": [1, {"b": "x", "c": {"b": 8.90}}], "b": [true, null], "d": "b"} "#;

        assert_eq!(values(text, key("b")), [r#""x""#, "8.90", "[true, null]"]);

        let way = [
            Segment::Key("a".to_owned()),
            Segment::Index(1),
            Segment::Key("b".to_owned()),
        ];
        assert_eq!(values(text, |path, _| path == way), [r#""x""#]);
    }

    #[test]
    fn a_chosen_value_is_taken_whole() {
        let text = r#"{"secret": {"secret": 1, "list": [2]}, "other": {"secret": "\" }"}}"#;

        assert_eq!(
            values(text, key("secret")),
            [r#"{"secret": 1, "list": [2]}"#, r#""\" }""#]
        );
    }

    #[test]
    fn empty_and_escaped_parts_do_not_confuse_it() {
        let text = r#"[{}, [], "", {"a\u0062": 1}, {"ab": 2}]"#;

        assert_eq!(values(text, key("ab")), ["1", "2"]);
        assert_eq!(
            values(text, |path, _| path == [Segment::Index(2)]),
            [r#""""#]
        );
        assert_eq!(values(" 7 ", |path, _| path.is_empty()), ["7"]);
    }

    #[test]
    fn what_is_not_json_has_no_values() {
        assert_eq!(find("{\"a\": }", |_, _| true), None);
        assert_eq!(find("a=1&b=2", |_, _| true), None);
    }

    #[test]
    fn a_deep_text_does_not_end_the_process() {
        let text = format!("{}{}", "[".repeat(100), "]".repeat(100));

        assert_eq!(values(&text, |path, _| path.len() == 99), ["[]"]);
    }

    #[test]
    fn a_value_is_read_by_its_dotted_way() {
        let text = r#"{"order": {"items": [{"id": 1.50}]}, "name": "Ana", "name": "Bia"}"#;

        assert_eq!(get(text, "order.items.0.id"), Some("1.50"));
        assert_eq!(get(text, "name").map(as_text).as_deref(), Some("Bia"));
        assert_eq!(get(text, "order.items.1.id"), None);
        assert_eq!(get("not json", "order"), None);
    }

    #[test]
    fn splicing_keeps_every_other_byte() {
        let changes = [(1..2, "A".to_owned()), (3..4, "CC".to_owned())];

        assert_eq!(splice("abcde", &changes), "aAcCCe");
    }
}
