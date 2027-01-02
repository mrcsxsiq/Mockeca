//! A file of recorded HTTP sessions (HAR). Each request becomes an endpoint, and what the
//! server answered a response of it. Of the requests, only method, host and path are kept.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;

use super::{Found, ImportError, RESPONSE_LIMIT, address};
use crate::{
    mask::{HIDDEN, Mask},
    project::{Mock, MockBody},
};

#[derive(Deserialize)]
struct Har {
    log: Log,
}

#[derive(Deserialize)]
struct Log {
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    request: Request,
    response: Response,
}

#[derive(Deserialize)]
struct Request {
    method: String,
    url: String,
}

#[derive(Deserialize)]
struct Response {
    status: i64,
    #[serde(default)]
    headers: Vec<Header>,
    #[serde(default)]
    content: Content,
}

#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Content {
    #[serde(default)]
    mime_type: String,
    text: Option<String>,
    encoding: Option<String>,
}

impl Content {
    /// The body as text; `None` when it is not.
    fn text(&self) -> Option<Option<String>> {
        let Some(text) = &self.text else {
            return Some(None);
        };
        if self.encoding.as_deref() != Some("base64") {
            return Some(Some(text.clone()));
        }
        let bytes = STANDARD.decode(text.trim()).ok()?;
        String::from_utf8(bytes).ok().map(Some)
    }
}

pub(super) fn read(text: &str, mask: &Mask) -> Result<Found, ImportError> {
    // Some tools start the file with a byte order mark.
    let text = text.trim_start_matches('\u{feff}');
    let har: Har = serde_json::from_str(text).map_err(|_| ImportError::NotHar)?;
    let mut found = Found::default();
    for entry in har.log.entries {
        add(&mut found, entry, mask);
    }
    Ok(found)
}

fn add(found: &mut Found, entry: Entry, mask: &Mask) {
    let method = entry.request.method.to_ascii_uppercase();
    let Some((host, path)) = address(&entry.request.url) else {
        return;
    };
    // A request with no answer has the status 0.
    let Some(status) = u16::try_from(entry.response.status)
        .ok()
        .filter(|status| (100..600).contains(status))
    else {
        return;
    };
    found.requests += 1;
    let Some(body) = entry.response.content.text() else {
        found.skipped += 1;
        return;
    };

    let mut headers: Vec<(String, String)> = entry
        .response
        .headers
        .into_iter()
        // HTTP/2 writes the status as a header of this kind.
        .filter(|header| !header.name.starts_with(':'))
        .map(|header| (header.name, header.value))
        .collect();
    let typed = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    let mime = entry.response.content.mime_type;
    if !typed && !mime.is_empty() && body.is_some() {
        headers.push(("Content-Type".to_owned(), mime));
    }
    let kept = mask.kept_headers(&headers);
    let secrets: Vec<String> = kept
        .iter()
        .filter(|(name, value)| value == HIDDEN && mask.hides(name))
        .map(|(name, _)| name.clone())
        .collect();
    let body = body.map(|text| {
        let hidden = mask.body(&text);
        let more = hidden.matches(HIDDEN).count() - text.matches(HIDDEN).count();
        found.tokens += more;
        MockBody::Text { text: hidden }
    });
    for name in secrets {
        found.secret(&name);
    }

    let item = found.item(&method, &host, &path);
    let same = |mock: &Mock| mock.status == Some(status) && mock.body == body;
    if item.responses.iter().any(same) {
        return;
    }
    if item.responses.len() >= RESPONSE_LIMIT {
        found.skipped += 1;
        return;
    }
    let taken = item
        .responses
        .iter()
        .filter(|mock| mock.status == Some(status))
        .count();
    let name = match taken {
        0 => status.to_string(),
        taken => format!("{status} ({})", taken + 1),
    };
    item.responses.push(Mock {
        id: String::new(),
        name,
        status: Some(status),
        delay_ms: 0,
        headers: kept,
        body,
        failure: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = include_str!("../../../../fixtures/import/session.har");

    #[test]
    fn each_request_is_an_endpoint_with_its_responses_and_no_secret() {
        let found = read(SESSION, &Mask::default()).unwrap();

        let items: Vec<_> = found
            .items
            .iter()
            .map(|item| {
                (
                    item.method.as_str(),
                    item.path.as_str(),
                    item.responses.len(),
                )
            })
            .collect();
        assert_eq!(
            items,
            [("GET", "/v1/orders", 2), ("POST", "/v1/payments", 1)]
        );
        // The image is not text, and is left out.
        assert_eq!((found.requests, found.skipped), (5, 1));
        assert_eq!((found.tokens, found.cookies), (1, 1));
        assert_eq!(found.items[0].host, "api.example.com");

        let first = &found.items[0].responses[0];
        assert_eq!(first.name, "200");
        assert_eq!(
            first.headers,
            [
                ("Content-Type".to_owned(), "application/json".to_owned()),
                ("Set-Cookie".to_owned(), HIDDEN.to_owned()),
            ]
        );
        let paid = &found.items[1].responses[0];
        assert_eq!(
            paid.body,
            Some(MockBody::Text {
                text: r#"{"paid":true,"access_token":"(hidden)"}"#.to_owned()
            })
        );
        assert!(!format!("{found:?}").contains("secret-"));
    }

    #[test]
    fn what_is_not_a_har_file_is_refused() {
        assert_eq!(read("{}", &Mask::default()), Err(ImportError::NotHar));
        assert_eq!(read("curl", &Mask::default()), Err(ImportError::NotHar));
    }
}
