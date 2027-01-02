//! The project as a folder, to be opened or kept in Git.

use std::{fs, path::Path};

use super::{ExportError, Include, hide, recorded};
use crate::{
    mask::Mask,
    project::{
        self, Action, Choice, Field, Match, Mock, MockBody, Project, Respond, Rule, RuleSet,
    },
    recordings,
};

/// Writes a copy of the project beside `to` and renames it there, so that a failure leaves no
/// half a project.
pub(super) fn write(
    project: &Project,
    folder: &Path,
    include: Include,
    mask: &Mask,
    to: &Path,
) -> Result<usize, ExportError> {
    // What is there is never written over: it may not be a project.
    let taken = to.exists() && !fs::read_dir(to).is_ok_and(|mut entries| entries.next().is_none());
    if taken {
        return Err(ExportError::Taken);
    }
    let (Some(parent), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(ExportError::Taken);
    };
    let name = name.to_string_lossy();
    let temporary = parent.join(format!(".{name}.{}", std::process::id()));
    let written = fill(project, folder, include, mask, &temporary)
        .and_then(|count| Ok(fs::rename(&temporary, to).map(|()| count)?));
    if written.is_err() {
        let _ = fs::remove_dir_all(&temporary);
    }
    written
}

fn fill(
    project: &Project,
    folder: &Path,
    include: Include,
    mask: &Mask,
    to: &Path,
) -> Result<usize, ExportError> {
    let copy = shared(project, include, mask);
    copy_files(&copy, folder, mask, to)?;
    copy.save(to)?;
    if include.recordings {
        for id in copy.endpoints.keys() {
            for recording in recorded(folder, id, mask) {
                recordings::save(to, id, &recording)?;
            }
        }
    }
    Ok(copy.endpoints.len())
}

/// The project with what goes along, and its secrets hidden.
fn shared(project: &Project, include: Include, mask: &Mask) -> Project {
    let mut copy = project.clone();
    for endpoint in copy.endpoints.values_mut() {
        if include.mocks {
            endpoint
                .mocks
                .iter_mut()
                .for_each(|mock| hide_mock(mock, mask));
        } else {
            endpoint.mocks.clear();
            if !matches!(endpoint.respond, Respond::Real { .. }) {
                let delay_ms = endpoint.respond.delay_ms();
                endpoint.respond = Respond::None { delay_ms };
            }
        }
        match &mut endpoint.matching {
            Match::Query { params } => {
                params
                    .iter_mut()
                    .for_each(|(name, value)| hide(mask, name, value));
            }
            Match::Body { field, value } => hide(mask, last(field), value),
            Match::Path | Match::Graphql { .. } => {}
        }
    }
    if include.rules {
        copy.rules.iter_mut().for_each(|rule| hide_rule(rule, mask));
    } else {
        copy.rules.clear();
    }
    if !include.scenarios {
        copy.scenarios.clear();
    }
    for scenario in &mut copy.scenarios {
        if !include.mocks {
            scenario
                .choices
                .retain(|_, choice| !matches!(choice, Choice::Mock(_)));
        }
        if !include.rules && matches!(scenario.rules, RuleSet::Only(_)) {
            scenario.rules = RuleSet::None;
        }
    }
    copy
}

fn hide_mock(mock: &mut Mock, mask: &Mask) {
    mock.headers = mask.headers(&mock.headers);
    if let Some(MockBody::Text { text }) = &mut mock.body {
        *text = mask.body(text);
    }
}

fn hide_rule(rule: &mut Rule, mask: &Mask) {
    for condition in &mut rule.conditions {
        let name = match condition.field {
            // A cookie is a secret whatever its name.
            Field::Cookie => "cookie",
            _ => condition.name.as_deref().unwrap_or_default(),
        };
        hide(mask, name, &mut condition.value);
    }
    for action in &mut rule.actions {
        match action {
            Action::ReplaceBody { text } => *text = mask.body(text),
            Action::ChangeField { path, value } => hide(mask, last(path), value),
            _ => {}
        }
    }
}

/// The last name of a dotted path.
fn last(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Copies what file mocks send. A file of text has its secrets hidden too.
fn copy_files(project: &Project, folder: &Path, mask: &Mask, to: &Path) -> Result<(), ExportError> {
    let mocks = project
        .endpoints
        .values()
        .flat_map(|endpoint| &endpoint.mocks);
    for mock in mocks {
        let Some(MockBody::File { file }) = &mock.body else {
            continue;
        };
        let from = project::file_path(folder, file)?;
        let bytes = match String::from_utf8(fs::read(from)?) {
            Ok(text) => mask.body(&text).into_bytes(),
            Err(binary) => binary.into_bytes(),
        };
        let target = to.join(file);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(target, bytes)?;
    }
    Ok(())
}
