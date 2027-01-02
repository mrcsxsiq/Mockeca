//! The export of the open project.

use std::path::PathBuf;

use mockeca_core::export::{self, Format, Include};

use crate::{Engine, EngineError, failed, lock};

#[derive(Clone, Copy, uniffi::Enum)]
pub enum ExportFormat {
    Folder,
    Har,
    OpenApi,
}

/// What goes along.
#[derive(uniffi::Record)]
pub struct ExportInclude {
    pub recordings: bool,
    pub mocks: bool,
    pub rules: bool,
    pub scenarios: bool,
}

#[uniffi::export]
impl Engine {
    /// Writes the open project to `destination`, with its secrets hidden, and returns how
    /// many endpoints or, in HAR, how many responses it has.
    pub fn export_project(
        &self,
        format: ExportFormat,
        include: &ExportInclude,
        destination: String,
    ) -> Result<u32, EngineError> {
        let format = match format {
            ExportFormat::Folder => Format::Folder,
            ExportFormat::Har => Format::Har,
            ExportFormat::OpenApi => Format::OpenApi,
        };
        let include = Include {
            recordings: include.recordings,
            mocks: include.mocks,
            rules: include.rules,
            scenarios: include.scenarios,
        };
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let (project, folder) = proxy.open_project().map_err(failed)?;
        let count = export::export(
            &project,
            &folder,
            format,
            include,
            &PathBuf::from(destination),
        )
        .map_err(failed)?;
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }
}
