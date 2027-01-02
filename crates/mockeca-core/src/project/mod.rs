//! A project: a folder `Name.mockeca` of JSON files, meant for Git (SPEC section 11).

mod model;
mod validate;

use crate::{
    hosts::{self, HostAction},
    mask, recordings,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

use serde::{Serialize, de::DeserializeOwned};

pub use model::*;

const SETTINGS: &str = "project.json";
const ENDPOINTS: &str = "endpoints";
const RULES: &str = "rules.json";
const SCENARIOS: &str = "scenarios.json";
const FILES: &str = "files";
/// Recordings and per-user state: never shared.
const LOCAL: &str = ".local";

/// What a project folder holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Project {
    pub settings: Settings,
    /// By id, which is the name of the file. This is the order of the project.
    pub endpoints: BTreeMap<String, Endpoint>,
    pub rules: Vec<Rule>,
    pub scenarios: Vec<Scenario>,
}

/// A file of the project that cannot be used, and why.
#[derive(Debug, thiserror::Error)]
#[error("{file}: {reason}")]
pub struct ProjectError {
    /// Relative to the folder of the project.
    pub file: String,
    pub reason: String,
}

impl ProjectError {
    pub(crate) fn new(file: impl Into<String>, reason: impl ToString) -> Self {
        Self {
            file: file.into(),
            reason: reason.to_string(),
        }
    }
}

impl Project {
    /// Lists a host of the project with an action, or stops listing it with none.
    pub fn set_host(&mut self, pattern: &str, action: Option<HostAction>) {
        let wanted = hosts::normalized(pattern);
        let hosts = &mut self.settings.hosts;
        let place = hosts
            .iter()
            .position(|host| hosts::normalized(&host.pattern) == wanted);
        match (place, action) {
            (Some(place), Some(action)) => hosts[place].action = action,
            (Some(place), None) => {
                hosts.remove(place);
            }
            (None, Some(action)) => hosts.push(Host {
                pattern: wanted,
                action,
            }),
            (None, None) => {}
        }
    }

    /// Hides a name besides the default ones, or stops hiding it. A default one is always
    /// hidden.
    pub fn set_hidden(&mut self, name: &str, hidden: bool) {
        let name = name.trim().to_lowercase();
        let default = mask::DEFAULT_NAMES.contains(&name.as_str());
        let mask = &mut self.settings.mask;
        mask.retain(|kept| kept.to_lowercase() != name);
        if hidden && !default && !name.is_empty() {
            mask.push(name);
        }
    }

    /// Reads the folder. `project.json` must be there; the other files may be missing.
    pub fn load(folder: &Path) -> Result<Self, ProjectError> {
        let settings: Settings = read(folder, SETTINGS)?
            .ok_or_else(|| ProjectError::new(SETTINGS, "the file is not there"))?;
        let mut endpoints = BTreeMap::new();
        for id in endpoint_ids(folder)? {
            let file = endpoint_file(&id);
            if let Some(endpoint) = read(folder, &file)? {
                endpoints.insert(id, endpoint);
            }
        }
        let rules: Option<Rules> = read(folder, RULES)?;
        let scenarios: Option<Scenarios> = read(folder, SCENARIOS)?;

        for (file, version) in [
            (RULES, rules.as_ref().map(|file| file.version)),
            (SCENARIOS, scenarios.as_ref().map(|file| file.version)),
        ] {
            validate::version(file, version.unwrap_or(VERSION))?;
        }
        let project = Self {
            settings,
            endpoints,
            rules: rules.map_or_else(Vec::new, |file| file.rules),
            scenarios: scenarios.map_or_else(Vec::new, |file| file.scenarios),
        };
        project.validate()?;
        project.check_files(folder)?;
        Ok(project)
    }

    /// Makes a project of `folder`, which may not exist yet, unless it is one already. A
    /// folder with other things in it is left alone.
    pub fn create(folder: &Path) -> Result<(), ProjectError> {
        if folder.join(SETTINGS).exists() {
            return Ok(());
        }
        // Hidden files, such as those of the Finder or of Git, do not count.
        let used = fs::read_dir(folder).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        });
        if used {
            let reason = "choose an empty folder or a project folder";
            return Err(ProjectError::new(SETTINGS, reason));
        }
        Self::default().save(folder)
    }

    /// Writes the files whose content changed, each one in full or not at all. Files of
    /// endpoints that are not in `self` are left alone: see [`delete_endpoint`].
    pub fn save(&self, folder: &Path) -> Result<(), ProjectError> {
        self.validate()?;
        let directory = folder.join(ENDPOINTS);
        fs::create_dir_all(&directory).map_err(|error| ProjectError::new(ENDPOINTS, error))?;

        ignore_local(folder)?;
        write(folder, SETTINGS, &self.settings)?;
        for (id, endpoint) in &self.endpoints {
            write(folder, &endpoint_file(id), endpoint)?;
        }
        let rules = Rules {
            version: VERSION,
            rules: self.rules.clone(),
        };
        write(folder, RULES, &rules)?;
        let scenarios = Scenarios {
            version: VERSION,
            scenarios: self.scenarios.clone(),
        };
        write(folder, SCENARIOS, &scenarios)
    }

    /// Writes the files that differ from those of `before`, and no other, so that what was
    /// written by hand stays as it is. The file of an endpoint that was removed goes too.
    pub fn save_changes(&self, before: &Self, folder: &Path) -> Result<(), ProjectError> {
        self.validate()?;
        if before.settings != self.settings {
            write(folder, SETTINGS, &self.settings)?;
        }
        // Before the endpoints, so that no rule or scenario points to what is gone.
        if before.rules != self.rules {
            let rules = Rules {
                version: VERSION,
                rules: self.rules.clone(),
            };
            write(folder, RULES, &rules)?;
        }
        if before.scenarios != self.scenarios {
            let scenarios = Scenarios {
                version: VERSION,
                scenarios: self.scenarios.clone(),
            };
            write(folder, SCENARIOS, &scenarios)?;
        }
        let directory = folder.join(ENDPOINTS);
        fs::create_dir_all(&directory).map_err(|error| ProjectError::new(ENDPOINTS, error))?;
        for (id, endpoint) in &self.endpoints {
            if before.endpoints.get(id) != Some(endpoint) {
                write(folder, &endpoint_file(id), endpoint)?;
            }
        }
        let mut removed = before.endpoints.keys();
        removed.try_for_each(|id| match self.endpoints.contains_key(id) {
            true => Ok(()),
            false => delete_endpoint(folder, id),
        })
    }

    /// An id for a new endpoint, from its method and path, that no other has.
    pub fn new_endpoint_id(&self, method: &str, path: &str) -> String {
        let words: Vec<String> = [method]
            .into_iter()
            .chain(path.split('/'))
            .map(|part| {
                part.chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect::<String>()
                    .to_ascii_lowercase()
            })
            .filter(|word| !word.is_empty())
            .collect();
        let name = words.join("-");

        let mut id = name.clone();
        let mut number = 2;
        while self.endpoints.contains_key(&id) {
            id = format!("{name}-{number}");
            number += 1;
        }
        id
    }
}

/// Changes the unmatched policy in `project.json`, and no other file.
pub fn set_unmatched(folder: &Path, unmatched: Unmatched) -> Result<(), ProjectError> {
    let mut settings: Settings = read(folder, SETTINGS)?
        .ok_or_else(|| ProjectError::new(SETTINGS, "the file is not there"))?;
    settings.unmatched = unmatched;
    write(folder, SETTINGS, &settings)
}

/// Copies `source` into the `files` folder of the project, and returns its path there. A file
/// of the same name and content is used again; one that differs keeps its name.
pub fn add_file(folder: &Path, source: &Path) -> Result<String, ProjectError> {
    let failed = |error: io::Error| ProjectError::new(FILES, error);
    let content = fs::read(source).map_err(failed)?;
    let name = source.file_name().and_then(|name| name.to_str());
    let name = name.ok_or_else(|| ProjectError::new(FILES, "the file has no name"))?;
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    fs::create_dir_all(folder.join(FILES)).map_err(failed)?;

    let mut taken = name.to_owned();
    let mut number = 2;
    loop {
        let target = folder.join(FILES).join(&taken);
        match fs::read(&target) {
            Ok(kept) if kept == content => break,
            Ok(_) => {
                taken = format!("{stem}-{number}{extension}");
                number += 1;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::write(&target, &content).map_err(failed)?;
                break;
            }
            Err(error) => return Err(failed(error)),
        }
    }
    Ok(format!("{FILES}/{taken}"))
}

/// Removes the file of an endpoint, and what was recorded of it.
pub fn delete_endpoint(folder: &Path, id: &str) -> Result<(), ProjectError> {
    recordings::remove_all(folder, id)?;
    let file = endpoint_file(id);
    match fs::remove_file(folder.join(&file)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(ProjectError::new(file, error))
        }
        _ => Ok(()),
    }
}

/// The path of a file mock, if it stays inside the `files` folder of the project. A project
/// comes from other people: it must not make the proxy send a file of this computer.
pub fn file_path(folder: &Path, file: &str) -> Result<PathBuf, ProjectError> {
    let path = Path::new(file);
    let mut parts = path.components();
    let inside = matches!(parts.next(), Some(Component::Normal(first)) if first == FILES)
        && path.components().count() > 1
        && parts.all(|part| matches!(part, Component::Normal(_)));
    if !inside {
        let reason = "a file mock must name a file inside the `files` folder";
        return Err(ProjectError::new(file, reason));
    }

    let full = folder.join(path);
    let real = full
        .canonicalize()
        .map_err(|error| ProjectError::new(file, error))?;
    let files = folder
        .join(FILES)
        .canonicalize()
        .map_err(|error| ProjectError::new(FILES, error))?;
    if !real.starts_with(&files) {
        let reason = "the file leads outside the project, through a link";
        return Err(ProjectError::new(file, reason));
    }
    Ok(real)
}

/// What the files of a folder looked like, to notice that they changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot(BTreeMap<PathBuf, (Option<SystemTime>, u64)>);

impl Snapshot {
    /// Looks at the shared files of a project. `.local` does not count.
    pub fn of(folder: &Path) -> Self {
        let mut files = BTreeMap::new();
        let mut folders = vec![folder.to_path_buf()];
        while let Some(next) = folders.pop() {
            let Ok(entries) = fs::read_dir(next) else {
                continue;
            };
            for entry in entries.flatten() {
                // Hidden: `.local`, `.git` and the half written files of `write`.
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                match entry.metadata() {
                    Ok(metadata) if metadata.is_dir() => folders.push(entry.path()),
                    Ok(metadata) => {
                        let seen = (metadata.modified().ok(), metadata.len());
                        files.insert(entry.path(), seen);
                    }
                    Err(_) => {}
                }
            }
        }
        Self(files)
    }
}

fn endpoint_file(id: &str) -> String {
    format!("{ENDPOINTS}/{id}.json")
}

fn endpoint_ids(folder: &Path) -> Result<Vec<String>, ProjectError> {
    let entries = match fs::read_dir(folder.join(ENDPOINTS)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(ProjectError::new(ENDPOINTS, error)),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| ProjectError::new(ENDPOINTS, error))?
            .path();
        let name = path.file_name().and_then(|name| name.to_str());
        if let Some(id) = name.and_then(|name| name.strip_suffix(".json"))
            && !id.starts_with('.')
        {
            ids.push(id.to_owned());
        }
    }
    ids.sort();
    Ok(ids)
}

fn read<T: DeserializeOwned>(folder: &Path, file: &str) -> Result<Option<T>, ProjectError> {
    let bytes = match fs::read(folder.join(file)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ProjectError::new(file, error)),
    };
    // The message of `serde_json` says the line and the column.
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| ProjectError::new(file, error))
}

/// Two spaces of indent and a final newline, so that differences in Git are small.
pub(crate) fn write<T: Serialize>(
    folder: &Path,
    file: &str,
    value: &T,
) -> Result<(), ProjectError> {
    let mut bytes =
        serde_json::to_vec_pretty(value).map_err(|error| ProjectError::new(file, error))?;
    bytes.push(b'\n');
    replace(&folder.join(file), &bytes).map_err(|error| ProjectError::new(file, error))
}

/// Writes beside the file and renames, so that a crash never leaves half a file.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = path.with_file_name(format!(".{name}.{}", std::process::id()));
    let mut file = fs::File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temporary, path)
}

pub(crate) fn ignore_local(folder: &Path) -> Result<(), ProjectError> {
    const FILE: &str = ".gitignore";
    let path = folder.join(FILE);
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    let line = format!("{LOCAL}/");
    if text.lines().any(|known| known.trim() == line) {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&line);
    text.push('\n');
    replace(&path, text.as_bytes()).map_err(|error| ProjectError::new(FILE, error))
}
