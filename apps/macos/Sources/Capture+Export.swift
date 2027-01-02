import AppKit
import UniformTypeIdentifiers

/// What the export sheet asks of the engine and of the Mac.
extension Capture {
    var exportActions: ExportActions {
        ExportActions(
            destination: { [weak self] format in
                let panel = NSSavePanel()
                let name = self?.project ?? "Project"
                switch format {
                case .folder:
                    panel.nameFieldStringValue = "\(name).mockeca"
                case .har:
                    panel.nameFieldStringValue = "\(name).har"
                    panel.allowedContentTypes = [UTType(filenameExtension: "har") ?? .json]
                case .openApi:
                    panel.nameFieldStringValue = "\(name).openapi.json"
                    panel.allowedContentTypes = [.json]
                }
                return panel.runModal() == .OK ? panel.url : nil
            },
            export: { [weak self] format, include, destination in
                guard let engine = self?.engine else { throw CancellationError() }
                let path = destination.path(percentEncoded: false)
                _ = try await Task.detached {
                    try engine.exportProject(format: format, include: include, destination: path)
                }.value
            }
        )
    }

    /// Shows the export sheet as it starts.
    func showExport() {
        exporter.reset()
        transfer = .exporting
        showingTransfer = true
    }
}
