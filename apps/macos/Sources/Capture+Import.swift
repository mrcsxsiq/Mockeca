import Foundation

/// What the import sheet asks of the engine.
extension Capture {
    var importActions: ImportActions {
        ImportActions(
            preview: { [weak self] source, text in
                guard let engine = self?.engine else { throw CancellationError() }
                return try await Task.detached { try engine.previewImport(source: source, text: text) }.value
            },
            add: { [weak self] source, text, choices in
                guard let engine = self?.engine else { throw CancellationError() }
                _ = try await Task.detached {
                    try engine.importEndpoints(source: source, text: text, choices: choices)
                }.value
                self?.projectEdited()
            }
        )
    }

    /// Shows the import sheet, empty.
    func showImport() {
        importer.reset()
        transfer = .importing
        showingTransfer = true
    }
}
