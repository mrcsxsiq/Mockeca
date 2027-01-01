//! The responses saved from the server, as the app lists and uses them.

use std::fmt::Write as _;

use mockeca_core::recordings::Recording;

use crate::{Engine, EngineError, MockRef, NameValue, failed, lock};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecordingRef {
    pub endpoint: String,
    pub recording: String,
}

/// A recording in the list of its endpoint.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecordingInfo {
    pub id: String,
    pub status: u16,
    /// Milliseconds since 1970.
    pub recorded_at_ms: u64,
}

/// What was recorded, with its secrets hidden. It is read only.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecordingDetails {
    pub status: u16,
    pub recorded_at_ms: u64,
    pub headers: Vec<NameValue>,
    pub body: Option<String>,
    /// The request that was answered, as it reads.
    pub request: String,
}

impl From<Recording> for RecordingDetails {
    fn from(recording: Recording) -> Self {
        let asked = recording.request;
        let mut request = format!("{} {} HTTP/1.1", asked.method, asked.target);
        for (name, value) in &asked.headers {
            let _ = write!(request, "\n{name}: {value}");
        }
        if let Some(body) = &asked.body {
            let _ = write!(request, "\n\n{body}");
        }
        Self {
            status: recording.status,
            recorded_at_ms: recording.recorded_at_ms,
            headers: recording
                .headers
                .into_iter()
                .map(|(name, value)| NameValue { name, value })
                .collect(),
            body: recording.body,
            request,
        }
    }
}

#[uniffi::export]
impl Engine {
    /// Saves what the server sent in the exchange `id`, with its secrets hidden. The endpoint
    /// is added to the project when it has none.
    pub fn save_recording(&self, id: u64) -> Result<RecordingRef, EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        let (endpoint, recording) = proxy.save_recording(id).map_err(failed)?;
        Ok(RecordingRef {
            endpoint,
            recording,
        })
    }

    /// The recordings of an endpoint, the newest first.
    pub fn recordings(&self, endpoint: &str) -> Vec<RecordingInfo> {
        let proxy = lock(&self.proxy);
        let recordings = proxy.as_ref().map(|proxy| proxy.recordings(endpoint));
        recordings
            .unwrap_or_default()
            .into_iter()
            .map(|(id, recording)| RecordingInfo {
                id,
                status: recording.status,
                recorded_at_ms: recording.recorded_at_ms,
            })
            .collect()
    }

    pub fn recording(&self, recording: RecordingRef) -> Option<RecordingDetails> {
        let proxy = lock(&self.proxy);
        let proxy = proxy.as_ref()?;
        let found = proxy.recording(&recording.endpoint, &recording.recording)?;
        Some(found.into())
    }

    pub fn remove_recording(&self, recording: RecordingRef) -> Result<(), EngineError> {
        let proxy = lock(&self.proxy);
        let proxy = proxy
            .as_ref()
            .ok_or_else(|| failed("the proxy is not running"))?;
        proxy
            .remove_recording(&recording.endpoint, &recording.recording)
            .map_err(failed)
    }

    /// Copies a recording into a response to edit, which is part of the project. What answers
    /// stays.
    pub fn mock_recording(
        &self,
        recording: RecordingRef,
        name: &str,
    ) -> Result<MockRef, EngineError> {
        let found = {
            let proxy = lock(&self.proxy);
            proxy
                .as_ref()
                .and_then(|proxy| proxy.recording(&recording.endpoint, &recording.recording))
        };
        let found = found.ok_or_else(|| failed("the recording is no longer there"))?;
        self.edit(|project| {
            Ok(MockRef {
                mock: project.mock_from(&recording.endpoint, &found, name)?,
                endpoint: recording.endpoint.clone(),
            })
        })
    }
}
