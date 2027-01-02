import Foundation
import Observation

extension Error {
    /// What went wrong, in the words of the engine when it is the engine's.
    var said: String {
        if case let EngineError.Failed(message) = self as any Error { message } else { localizedDescription }
    }
}

/// What the import sheet asks of the engine.
@MainActor
struct ImportActions {
    var preview: (ImportSource, String) async throws -> ImportPreview
    var add: (ImportSource, String, [ImportChoice]) async throws -> Void

    static let none = ImportActions(
        preview: { _, _ in ImportPreview(items: [], requests: 0, tokens: 0, cookies: 0, skipped: 0) },
        add: { _, _, _ in }
    )
}

/// A file or a command being imported: what it has, and what of it is wanted.
@MainActor @Observable
final class ImportModel {
    static let sizeLimit = 100_000_000

    var actions = ImportActions.none
    private(set) var source = ImportSource.har
    var command = ""
    /// The file chosen for each format, which is of no use to the others.
    private var files: [ImportSource: (name: String, text: String)] = [:]
    private(set) var preview: ImportPreview?
    private(set) var problem: String?
    private(set) var adding = false
    var unchecked: Set<Int> = []
    var ways: [Int: ImportWay] = [:]

    var fileName: String? {
        files[source]?.name
    }

    var text: String {
        source == .curl ? command : files[source]?.text ?? ""
    }

    var items: [ImportItem] {
        preview?.items ?? []
    }

    var chosen: [ImportChoice] {
        items.indices
            .filter { !unchecked.contains($0) }
            .map { ImportChoice(item: UInt32($0), way: way(of: $0)) }
    }

    func way(of index: Int) -> ImportWay {
        ways[index] ?? .merge
    }

    func reset() {
        source = .har
        command = ""
        files = [:]
        show(nil)
    }

    func pick(_ source: ImportSource) async {
        self.source = source
        await refresh()
    }

    func read(_ url: URL) async {
        // A file chosen in a panel may need the access to be asked for.
        let scoped = url.startAccessingSecurityScopedResource()
        defer {
            if scoped {
                url.stopAccessingSecurityScopedResource()
            }
        }
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
        guard size <= Self.sizeLimit else {
            show(nil, problem: String(localized: "The file is larger than 100 MB."))
            return
        }
        guard let text = try? String(contentsOf: url, encoding: .utf8) else {
            show(nil, problem: String(localized: "The file could not be read as text."))
            return
        }
        files[source] = (url.lastPathComponent, text)
        await refresh()
    }

    /// Reads again what was chosen or typed.
    func refresh() async {
        let (source, text) = (source, text)
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            show(nil)
            return
        }
        do {
            let found = try await actions.preview(source, text)
            // What was typed since has its own reading.
            guard source == self.source, text == self.text else { return }
            show(found)
        } catch {
            guard source == self.source, text == self.text else { return }
            show(nil, problem: Self.refusal(of: source))
        }
    }

    /// Whether the chosen items were added.
    func add() async -> Bool {
        guard !adding, !chosen.isEmpty else { return false }
        adding = true
        defer { adding = false }
        do {
            try await actions.add(source, text, chosen)
            return true
        } catch {
            problem = error.said
            return false
        }
    }

    private func show(_ preview: ImportPreview?, problem: String? = nil) {
        self.preview = preview
        self.problem = problem
        unchecked = []
        ways = [:]
    }

    private static func refusal(of source: ImportSource) -> String {
        switch source {
        case .har: String(localized: "This is not a HAR file with HTTP requests.")
        case .curl: String(localized: "No cURL command with an address was found here.")
        case .postman: String(localized: "This is not a Postman collection of version 2.")
        case .openApi: String(localized: "This is not an OpenAPI 3 file.")
        }
    }
}
