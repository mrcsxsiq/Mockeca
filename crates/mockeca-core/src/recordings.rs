//! Real responses of the server, saved on this computer (SPEC section 4). They stay in
//! `.local`, which is not shared with the project, and their secrets are hidden before they
//! are written.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use hudsucker::hyper::Uri;
use serde::{Deserialize, Serialize};

use crate::{
    capture::{Record, Text},
    mask::Mask,
    next::Unusable,
    project::{self, ProjectError, VERSION},
};

/// The most recordings of one endpoint. The oldest go.
pub const KEPT: usize = 20;

const FOLDER: &str = ".local/recordings";

/// What the server answered once, and what was asked of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recording {
    pub version: u32,
    /// Milliseconds since 1970.
    pub recorded_at_ms: u64,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub request: SavedRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedRequest {
    pub method: String,
    /// Path and query.
    pub target: String,
    pub headers: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

impl Recording {
    /// What the server sent in the exchange of `record`, with its secrets hidden. A mock is
    /// not something the server sent.
    pub fn of(record: &Record, mask: &Mask) -> Result<Self, Unusable> {
        let answer = record.server.as_ref().or_else(|| {
            let answer = record.response.as_ref()?;
            (!answer.message.headers.contains_key("x-mockeca")).then_some(answer)
        });
        let answer = match answer {
            Some(answer) => answer,
            None if record.response.is_some() => return Err(Unusable::NotFromServer),
            None => return Err(Unusable::NoResponse),
        };
        let body = match answer.message.text() {
            Text::Text(text) => Some(mask.body(&text)),
            Text::Empty => None,
            Text::Binary | Text::NotKept => return Err(Unusable::NotText),
        };
        let uri: Uri = record.url.parse().map_err(|_| Unusable::Address)?;
        let target = uri.path_and_query().map_or("/", |target| target.as_str());

        Ok(Self {
            version: VERSION,
            recorded_at_ms: now(),
            status: answer.status,
            headers: mask.kept_headers(&answer.message.header_list()),
            body,
            request: SavedRequest {
                method: record.method.to_string(),
                target: mask.target(target),
                headers: mask.kept_headers(&record.request.header_list()),
                body: match record.request.text() {
                    Text::Text(text) => Some(mask.body(&text)),
                    Text::Empty | Text::Binary | Text::NotKept => None,
                },
            },
        })
    }
}

/// Writes a recording of an endpoint, and returns its id.
pub fn save(folder: &Path, endpoint: &str, recording: &Recording) -> Result<String, ProjectError> {
    let directory = directory(folder, endpoint)?;
    project::ignore_local(folder)?;
    fs::create_dir_all(&directory).map_err(|error| ProjectError::new(FOLDER, error))?;

    let mut id = recording.recorded_at_ms.to_string();
    let mut number = 2;
    while directory.join(format!("{id}.json")).exists() {
        id = format!("{}-{number}", recording.recorded_at_ms);
        number += 1;
    }
    project::write(&directory, &format!("{id}.json"), recording)?;

    for (old, _) in list(folder, endpoint).into_iter().skip(KEPT) {
        remove(folder, endpoint, &old)?;
    }
    Ok(id)
}

/// The recordings of an endpoint and their ids, the newest first. A file that cannot be read
/// is left out.
pub fn list(folder: &Path, endpoint: &str) -> Vec<(String, Recording)> {
    let Ok(entries) = directory(folder, endpoint).and_then(|directory| {
        fs::read_dir(directory).map_err(|error| ProjectError::new(FOLDER, error))
    }) else {
        return Vec::new();
    };
    let mut recordings: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?;
            Some((id.to_owned(), read(folder, endpoint, id)?))
        })
        .collect();
    recordings.sort_by(|(first, one), (second, other)| {
        (other.recorded_at_ms, second).cmp(&(one.recorded_at_ms, first))
    });
    recordings
}

pub fn read(folder: &Path, endpoint: &str, id: &str) -> Option<Recording> {
    let file = directory(folder, endpoint).ok()?.join(file_name(id).ok()?);
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

pub fn remove(folder: &Path, endpoint: &str, id: &str) -> Result<(), ProjectError> {
    let file = directory(folder, endpoint)?.join(file_name(id)?);
    match fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(ProjectError::new(FOLDER, error))
        }
        _ => Ok(()),
    }
}

/// Removes all that was recorded of an endpoint.
pub fn remove_all(folder: &Path, endpoint: &str) -> Result<(), ProjectError> {
    match fs::remove_dir_all(directory(folder, endpoint)?) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(ProjectError::new(FOLDER, error))
        }
        _ => Ok(()),
    }
}

fn directory(folder: &Path, endpoint: &str) -> Result<PathBuf, ProjectError> {
    Ok(folder.join(FOLDER).join(plain(endpoint)?))
}

fn file_name(id: &str) -> Result<String, ProjectError> {
    Ok(format!("{}.json", plain(id)?))
}

/// An id is the name of one file: it must not lead anywhere else.
fn plain(id: &str) -> Result<&str, ProjectError> {
    if id.is_empty() || id.starts_with('.') || id.contains(['/', '\\']) {
        return Err(ProjectError::new(FOLDER, format!("`{id}` is not a name")));
    }
    Ok(id)
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}
