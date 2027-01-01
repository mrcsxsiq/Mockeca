//! Builds the answers that do not come from the server.

use std::io;

use hudsucker::{
    Body,
    futures::stream,
    hyper::{
        Response, StatusCode,
        body::Bytes,
        header::{CONTENT_TYPE, HeaderName, HeaderValue},
    },
};
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

use crate::project::{Mock, MockBody};

/// The header of every answer that is simulated. A real one never has it (SPEC section 3).
const MOCKED: HeaderName = HeaderName::from_static("x-mockeca");
const JSON: HeaderValue = HeaderValue::from_static("application/json; charset=utf-8");

/// The answer a mock describes.
pub fn response(mock: &Mock) -> Response<Body> {
    let text = match &mock.body {
        Some(MockBody::Text { text }) => text.clone(),
        // File mocks come with their own change.
        Some(MockBody::File { .. }) | None => String::new(),
    };
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = status_of(mock.status.unwrap_or(200));
    let headers = response.headers_mut();
    for (name, value) in &mock.headers {
        let name = HeaderName::from_bytes(name.as_bytes());
        if let (Ok(name), Ok(value)) = (name, HeaderValue::from_str(value)) {
            headers.append(name, value);
        }
    }
    if mock.body.is_some() && !headers.contains_key(CONTENT_TYPE) {
        headers.insert(CONTENT_TYPE, JSON);
    }
    marked(response, &mock.name)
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
