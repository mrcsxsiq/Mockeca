import AppKit
import UniformTypeIdentifiers

/// What the log screen asks of the engine and of the Mac.
extension Capture {
    var logActions: LogActions {
        LogActions(
            curl: { [weak self] id in
                guard let engine = self?.engine else { return nil }
                return await Task.detached { engine.details(id: id)?.curl }.value
            },
            passThrough: { [weak self] in self?.passThrough(host: $0) },
            read: { [weak self] in self?.read(host: $0) }
        )
    }

    /// Writes the log where the user says. It has no query, header or body of any request.
    func exportLog() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "mockeca.log"
        panel.allowedContentTypes = [.log]
        guard panel.runModal() == .OK, let file = panel.url else { return }
        do {
            try log.exported().write(to: file, atomically: true, encoding: .utf8)
        } catch {
            problem = error.localizedDescription
        }
    }
}
