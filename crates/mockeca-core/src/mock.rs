//! Builds the answers that do not come from the server.

use std::{io, path::Path};

use http_body_util::Full;
use hudsucker::{
    Body,
    futures::stream,
    hyper::{
        Response, StatusCode,
        body::Bytes,
        header::{
            CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, HeaderName, HeaderValue,
            TRANSFER_ENCODING,
        },
    },
};
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

use crate::{
    dynamic,
    facts::Facts,
    project::{Mock, MockBody, file_path},
};

/// The header of every answer that is simulated. A real one never has it (SPEC section 3).
const MOCKED: HeaderName = HeaderName::from_static("x-mockeca");
const JSON: HeaderValue = HeaderValue::from_static("application/json; charset=utf-8");

/// Whether the answer of a mock depends on the body of the request.
pub fn needs_body(mock: &Mock) -> bool {
    let in_body = matches!(&mock.body, Some(MockBody::Text { text }) if dynamic::uses_body(text));
    in_body
        || mock
            .headers
            .iter()
            .any(|(_, value)| dynamic::uses_body(value))
}

/// The answer a mock describes, with its dynamic values filled in. The files of file mocks are
/// in `folder`, and are sent as they are.
///
/// Only a file can fail: the message says which and why.
pub async fn response(
    mock: &Mock,
    folder: Option<&Path>,
    facts: &Facts,
) -> Result<Response<Body>, String> {
    let (body, content_type) = match &mock.body {
        Some(MockBody::Text { text }) => (Body::from(dynamic::body(text, facts)), Some(JSON)),
        Some(MockBody::File { file }) => {
            let folder = folder.ok_or("the project has no folder")?;
            let path = file_path(folder, file).map_err(|error| error.to_string())?;
            let bytes = tokio::fs::read(path)
                .await
                .map_err(|error| format!("{file}: {error}"))?;
            (
                Body::from(Full::new(Bytes::from(bytes))),
                Some(type_of(file)),
            )
        }
        None => (Body::empty(), None),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status_of(mock.status.unwrap_or(200));
    let headers = response.headers_mut();
    for (name, value) in &mock.headers {
        let name = HeaderName::from_bytes(name.as_bytes());
        if let (Ok(name), Ok(value)) = (name, HeaderValue::from_str(&dynamic::header(value, facts)))
        {
            headers.append(name, value);
        }
    }
    if let Some(content_type) = content_type
        && !headers.contains_key(CONTENT_TYPE)
    {
        headers.insert(CONTENT_TYPE, content_type);
    }
    Ok(marked(response, &mock.name))
}

/// The `Content-Type` of a file, by its extension.
fn type_of(file: &str) -> HeaderValue {
    let extension = Path::new(file).extension().and_then(|name| name.to_str());
    HeaderValue::from_static(match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("json") => "application/json; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("csv") => "text/csv; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("xml") => "application/xml",
        Some("pdf") => "application/pdf",
        Some("zip") => "application/zip",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    })
}

/// A JSON answer, byte for byte.
pub fn json(status: u16, body: String) -> Response<Body> {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status_of(status);
    let json = HeaderValue::from_static("application/json");
    response.headers_mut().insert(CONTENT_TYPE, json);
    response
}

/// What the unmatched policy "return an error" answers.
pub fn no_mock(status: u16) -> Response<Body> {
    let body = r#"{"error":"no_mock","message":"No mock for this endpoint."}"#;
    marked(json(status, body.to_owned()), "no mock")
}

/// Puts `text` in place of the body of an answer. It goes uncompressed, with its length, and
/// as JSON when that is what it is.
pub fn replace_body(response: &mut Response<Body>, text: String) {
    let headers = response.headers_mut();
    for name in [CONTENT_ENCODING, CONTENT_LENGTH, TRANSFER_ENCODING] {
        headers.remove(name);
    }
    headers.insert(CONTENT_LENGTH, HeaderValue::from(text.len()));
    let says_json = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"));
    if !says_json && serde_json::from_str::<serde::de::IgnoredAny>(&text).is_ok() {
        headers.insert(CONTENT_TYPE, JSON);
    }
    *response.body_mut() = Body::from(text);
}

/// No answer at all. The body fails before anything is written, so the connection is closed
/// (HTTP/1.1) or the stream is reset (HTTP/2) and the app sees a network error.
pub fn dropped() -> Response<Body> {
    let failure = io::Error::other("the connection was dropped on purpose");
    let body = stream::iter([Err::<Bytes, _>(failure)]);
    Response::new(Body::from_stream(body))
}

/// Says in a header that the answer is simulated, and by what. Names that are not plain text
/// are percent-encoded.
pub fn marked(mut response: Response<Body>, name: &str) -> Response<Body> {
    const ENCODED: AsciiSet = CONTROLS.add(b'%');
    let name = utf8_percent_encode(name, &ENCODED).to_string();
    if let Ok(value) = HeaderValue::from_str(&name) {
        response.headers_mut().insert(MOCKED, value);
    }
    response
}

fn status_of(status: u16) -> StatusCode {
    StatusCode::from_u16(status).unwrap_or(StatusCode::OK)
}
