//! Endpoints read from a file or a command, shown before they are added to the open project.

use mockeca_core::{
    import::{self, Found, Item, Source, Way},
    mask::Mask,
    project::Project,
};

use crate::{Engine, EngineError, failed, lock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ImportSource {
    Har,
    Curl,
    Postman,
    OpenApi,
}

impl From<ImportSource> for Source {
    fn from(source: ImportSource) -> Self {
        match source {
            ImportSource::Har => Self::Har,
            ImportSource::Curl => Self::Curl,
            ImportSource::Postman => Self::Postman,
            ImportSource::OpenApi => Self::OpenApi,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportItem {
    pub method: String,
    /// Empty when the endpoint is the same on every host.
    pub host: String,
    pub path: String,
    pub responses: u32,
    /// The status of each response, each one once.
    pub statuses: Vec<u16>,
    /// Of the request of a command.
    pub headers: u32,
    pub has_body: bool,
    /// The project has an endpoint for it.
    pub exists: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportPreview {
    pub items: Vec<ImportItem>,
    pub requests: u32,
    /// Secrets hidden in the responses, or left out with the request.
    pub tokens: u32,
    pub cookies: u32,
    /// Responses that are not taken.
    pub skipped: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ImportWay {
    Merge,
    Replace,
    Another,
}

impl From<ImportWay> for Way {
    fn from(way: ImportWay) -> Self {
        match way {
            ImportWay::Merge => Self::Merge,
            ImportWay::Replace => Self::Replace,
            ImportWay::Another => Self::Another,
        }
    }
}

/// An item of the preview to add, and what to do when the project has its endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ImportChoice {
    pub item: u32,
    pub way: ImportWay,
}

fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

fn statuses(item: &Item) -> Vec<u16> {
    let mut statuses: Vec<u16> = item
        .responses
        .iter()
        .filter_map(|mock| mock.status)
        .collect();
    statuses.sort_unstable();
    statuses.dedup();
    statuses
}

fn preview(found: Found, project: &Project) -> ImportPreview {
    let items = found
        .items
        .iter()
        .map(|item| ImportItem {
            method: item.method.clone(),
            host: item.host.clone().unwrap_or_default(),
            path: item.path.clone(),
            responses: count(item.responses.len()),
            statuses: statuses(item),
            headers: count(item.headers),
            has_body: item.has_body,
            exists: project.endpoint_of(item).is_some(),
        })
        .collect();
    ImportPreview {
        items,
        requests: count(found.requests),
        tokens: count(found.tokens),
        cookies: count(found.cookies),
        skipped: count(found.skipped),
    }
}

#[uniffi::export]
impl Engine {
    /// What `text` would add to the open project. Nothing is written.
    pub fn preview_import(
        &self,
        source: ImportSource,
        text: &str,
    ) -> Result<ImportPreview, EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        proxy
            .read_project(|project| {
                let mask = Mask::with(&project.settings.mask);
                import::read(source.into(), text, &mask).map(|found| preview(found, project))
            })
            .map_err(failed)?
            .map_err(failed)
    }

    /// Adds the chosen items of `text` and returns how many endpoints they made or changed.
    pub fn import_endpoints(
        &self,
        source: ImportSource,
        text: &str,
        choices: &[ImportChoice],
    ) -> Result<u32, EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let mask = proxy
            .read_project(|project| Mask::with(&project.settings.mask))
            .map_err(failed)?;
        let found = import::read(source.into(), text, &mask).map_err(failed)?;
        proxy
            .change_project(|project| {
                let mut added = 0;
                for choice in choices {
                    if let Some(item) = found.items.get(choice.item as usize) {
                        project.import(item, choice.way.into())?;
                        added += 1;
                    }
                }
                Ok(added)
            })
            .map_err(failed)
    }
}
