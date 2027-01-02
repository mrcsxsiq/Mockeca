import Foundation
import Observation

/// What the export sheet asks of the engine and of the Mac.
@MainActor
struct ExportActions {
    /// Where to write, or nil when the person gives up.
    var destination: (ExportFormat) -> URL?
    var export: (ExportFormat, ExportInclude, URL) async throws -> Void

    static let none = ExportActions(destination: { _ in nil }, export: { _, _, _ in })
}

/// What of a project can go along.
enum ExportPart: CaseIterable {
    case recordings, mocks, rules, scenarios
}

/// A project being exported: as what, and with what.
@MainActor @Observable
final class ExportModel {
    var actions = ExportActions.none
    var format = ExportFormat.folder {
        didSet { problem = nil }
    }

    private var left: Set<ExportPart> = []
    private(set) var problem: String?
    private(set) var exporting = false

    /// Whether the format has room for the part.
    func offers(_ part: ExportPart) -> Bool {
        switch format {
        case .folder: true
        case .har: part == .recordings
        case .openApi: part == .recordings || part == .mocks
        }
    }

    func includes(_ part: ExportPart) -> Bool {
        offers(part) && !left.contains(part)
    }

    func set(_ part: ExportPart, wanted: Bool) {
        if wanted {
            left.remove(part)
        } else {
            left.insert(part)
        }
        problem = nil
    }

    /// A HAR file without recordings would have nothing.
    var ready: Bool {
        !exporting && (format != .har || includes(.recordings))
    }

    func reset() {
        format = .folder
        left = []
        problem = nil
    }

    /// Whether the project was written.
    func export() async -> Bool {
        guard ready, let destination = actions.destination(format) else { return false }
        exporting = true
        defer { exporting = false }
        let include = ExportInclude(
            recordings: includes(.recordings),
            mocks: includes(.mocks),
            rules: includes(.rules),
            scenarios: includes(.scenarios)
        )
        do {
            try await actions.export(format, include, destination)
            problem = nil
            return true
        } catch {
            problem = error.said
            return false
        }
    }
}
