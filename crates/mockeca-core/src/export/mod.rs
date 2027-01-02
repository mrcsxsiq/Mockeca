//! A project written out for others: a folder of its own, its recorded responses as HAR, or
//! its endpoints as `OpenAPI`. What the mask hides is hidden in all of them.

mod folder;
mod har;
mod openapi;

use std::{fs, io, path::Path};

use crate::{
    mask::{HIDDEN, Mask},
    project::{Endpoint, Project, ProjectError},
    recordings::{self, Recording},
};

/// What the project is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// A `.mockeca` folder.
    Folder,
    /// The recorded responses, as HAR 1.2.
    Har,
    /// The endpoints and their responses, as `OpenAPI` 3 in JSON.
    OpenApi,
}

/// What goes along. HAR has only recordings, and `OpenAPI` recordings and mocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Include {
    pub recordings: bool,
    pub mocks: bool,
    pub rules: bool,
    pub scenarios: bool,
}

impl Default for Include {
    fn default() -> Self {
        Self {
            recordings: true,
            mocks: true,
            rules: true,
            scenarios: true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("a folder of that name is already there: choose another name")]
    Taken,
    #[error("a project cannot be exported into its own folder")]
    Inside,
    #[error("there is no recorded response to export")]
    NoRecordings,
    #[error("there is no endpoint to export")]
    NoEndpoints,
    #[error(transparent)]
    Project(#[from] ProjectError),
    #[error(transparent)]
    Write(#[from] io::Error),
}

/// Writes the project of `folder` to `to`, and returns how many endpoints or, in HAR, how
/// many responses it has.
pub fn export(
    project: &Project,
    folder: &Path,
    format: Format,
    include: Include,
    to: &Path,
) -> Result<usize, ExportError> {
    // Nothing of the project is written over by what it exports.
    let parent = to.parent().ok_or(ExportError::Taken)?;
    if parent.canonicalize()?.starts_with(folder.canonicalize()?) {
        return Err(ExportError::Inside);
    }
    let mask = Mask::with(&project.settings.mask);
    match format {
        Format::Folder => folder::write(project, folder, include, &mask, to),
        Format::Har => {
            let (document, count) = har::document(project, folder, &mask)?;
            write_file(to, document)?;
            Ok(count)
        }
        Format::OpenApi => {
            let (document, count) = openapi::document(project, folder, include, &mask, name(to))?;
            write_file(to, document)?;
            Ok(count)
        }
    }
}

/// The name of the project, for the title of a description: that of the file, without what
/// says its kind.
fn name(to: &Path) -> &str {
    let file = to
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("API");
    file.split('.')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("API")
}

/// Writes beside the file and renames, so that no half a file is ever there.
fn write_file(to: &Path, mut bytes: Vec<u8>) -> Result<(), ExportError> {
    bytes.push(b'\n');
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let temporary = to.with_file_name(format!(".{name}.{}", std::process::id()));
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, to).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })?;
    Ok(())
}

/// The recordings of an endpoint, the oldest first, hidden again: names may have been added
/// to the mask since they were saved.
fn recorded(folder: &Path, endpoint: &str, mask: &Mask) -> Vec<Recording> {
    recordings::list(folder, endpoint)
        .into_iter()
        .rev()
        .map(|(_, mut recording)| {
            recording.headers = mask.headers(&recording.headers);
            recording.body = recording.body.map(|body| mask.body(&body));
            recording.request.target = mask.target(&recording.request.target);
            recording.request.headers = mask.headers(&recording.request.headers);
            recording.request.body = recording.request.body.map(|body| mask.body(&body));
            recording
        })
        .collect()
}

/// The host of an endpoint: its own, or else the first one the project names in full.
fn host_of<'a>(project: &'a Project, endpoint: &'a Endpoint) -> Option<&'a str> {
    endpoint.host.as_deref().or_else(|| {
        let mut patterns = project
            .settings
            .hosts
            .iter()
            .map(|host| host.pattern.as_str());
        patterns.find(|pattern| !pattern.contains('*'))
    })
}

/// The value to write for a name: itself, unless the mask hides the name.
fn hide(mask: &Mask, name: &str, value: &mut String) {
    if mask.hides(name) && !value.is_empty() {
        HIDDEN.clone_into(value);
    }
}

#[cfg(test)]
mod tests;
