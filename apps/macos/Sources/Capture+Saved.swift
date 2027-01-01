import Foundation

/// Saving what the server sent, from a request or from all that passes.
extension Capture {
    /// The recording of the request of `row`. With no project open, a folder is asked for first.
    func save(_ row: TrafficRow) async -> RecordingRef? {
        await write(for: row) { try $0.saveRecording(id: $1) }
    }

    /// Saves the request of `row`, and opens a copy of its response to edit.
    func saveAndEdit(_ row: TrafficRow) async {
        guard let saved = await save(row), let engine else { return }
        let newest = engine.recordings(endpoint: saved.endpoint).first { $0.id == saved.recording }
        guard let newest else { return }
        let name = EndpointsModel.name(recordedAtMs: newest.recordedAtMs)
        guard let mock = await perform({ try engine.mockRecording(recording: saved, name: name) }) else { return }
        projectWasWritten()
        reveal = mock
        page = .endpoints
    }

    func saveAll(in batch: [TrafficEvent]) {
        let done: [UInt64] = batch.compactMap { event in
            if case let .done(id, _, _, _) = event { id } else { nil }
        }
        guard !done.isEmpty, let engine else { return }
        Task {
            // What the server did not send, and what is not text, is left out.
            let saved = await Task.detached {
                done.filter { (try? engine.saveRecording(id: $0)) != nil }
            }.value
            if !saved.isEmpty {
                projectWasWritten()
            }
        }
    }
}
