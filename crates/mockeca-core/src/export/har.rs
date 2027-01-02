//! The recorded responses of a project as HAR 1.2, which other tools open.

use std::path::Path;

use hudsucker::hyper::StatusCode;
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{ExportError, host_of, recorded};
use crate::{mask::Mask, project::Project, recordings::Recording};

/// The document and how many responses it has.
pub(super) fn document(
    project: &Project,
    folder: &Path,
    mask: &Mask,
) -> Result<(Vec<u8>, usize), ExportError> {
    let mut entries = Vec::new();
    for (id, endpoint) in &project.endpoints {
        let host = host_of(project, endpoint).unwrap_or("localhost");
        for recording in recorded(folder, id, mask) {
            entries.push((recording.recorded_at_ms, entry(&recording, host)));
        }
    }
    if entries.is_empty() {
        return Err(ExportError::NoRecordings);
    }
    entries.sort_by_key(|(at, _)| *at);
    let count = entries.len();
    let entries: Vec<Value> = entries.into_iter().map(|(_, entry)| entry).collect();
    let document = json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "Mockeca", "version": env!("CARGO_PKG_VERSION") },
            "entries": entries,
        }
    });
    let bytes = serde_json::to_vec_pretty(&document).map_err(std::io::Error::from)?;
    Ok((bytes, count))
}

/// Milliseconds since 1970 as RFC 3339.
pub(super) fn date(milliseconds: u64) -> String {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(milliseconds) * 1_000_000)
        .ok()
        .and_then(|date| date.format(&Rfc3339).ok())
        .unwrap_or_default()
}

fn entry(recording: &Recording, host: &str) -> Value {
    let request = &recording.request;
    let mut asked = json!({
        "method": request.method,
        "url": format!("https://{host}{}", request.target),
        "httpVersion": "HTTP/1.1",
        "cookies": [],
        "headers": pairs(&request.headers),
        "queryString": query(&request.target),
        "headersSize": -1,
        "bodySize": request.body.as_ref().map_or(0, String::len),
    });
    if let Some(body) = &request.body {
        asked["postData"] = json!({ "mimeType": kind(&request.headers), "text": body });
    }
    let body = recording.body.as_deref().unwrap_or_default();
    let status = StatusCode::from_u16(recording.status).ok();
    json!({
        "startedDateTime": date(recording.recorded_at_ms),
        "time": 0,
        "request": asked,
        "response": {
            "status": recording.status,
            "statusText": status.and_then(|status| status.canonical_reason()).unwrap_or_default(),
            "httpVersion": "HTTP/1.1",
            "cookies": [],
            "headers": pairs(&recording.headers),
            "content": { "size": body.len(), "mimeType": kind(&recording.headers), "text": body },
            "redirectURL": "",
            "headersSize": -1,
            "bodySize": body.len(),
        },
        "cache": {},
        "timings": { "send": 0, "wait": 0, "receive": 0 },
    })
}

fn pairs(headers: &[(String, String)]) -> Vec<Value> {
    headers
        .iter()
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect()
}

fn query(target: &str) -> Vec<Value> {
    let Some((_, query)) = target.split_once('?') else {
        return Vec::new();
    };
    let decoded = |text: &str| {
        let text = text.replace('+', " ");
        percent_decode_str(&text).decode_utf8_lossy().into_owned()
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            json!({ "name": decoded(name), "value": decoded(value) })
        })
        .collect()
}

/// The content type of a message, or that of text.
fn kind(headers: &[(String, String)]) -> &str {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map_or("text/plain", |(_, value)| value)
}
