import Foundation
import Observation

/// The projects that were opened on this Mac, the last one first.
@MainActor @Observable
final class ProjectList {
    struct Entry: Identifiable, Equatable {
        let folder: URL
        var openedAt: Date

        var id: String {
            folder.path
        }

        /// A project is the folder `Name.mockeca`.
        var name: String {
            folder.deletingPathExtension().lastPathComponent
        }
    }

    /// As many as are kept.
    static let limit = 30

    private(set) var entries: [Entry]
    private let defaults: UserDefaults
    private static let key = "recentProjects"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        entries = (defaults.array(forKey: Self.key) ?? []).compactMap { item in
            guard let item = item as? [String: Any], let path = item["path"] as? String,
                  let openedAt = item["openedAt"] as? Date else { return nil }
            return Entry(folder: URL(filePath: path, directoryHint: .isDirectory), openedAt: openedAt)
        }
    }

    func opened(_ folder: URL, at now: Date = .now) {
        let entry = Entry(folder: URL(filePath: folder.path, directoryHint: .isDirectory), openedAt: now)
        entries.removeAll { $0.id == entry.id }
        entries.insert(entry, at: 0)
        entries = Array(entries.prefix(Self.limit))
        save()
    }

    /// Takes it off the list. Its folder stays.
    func remove(_ entry: Entry) {
        entries.removeAll { $0.id == entry.id }
        save()
    }

    private func save() {
        defaults.set(entries.map { ["path": $0.folder.path, "openedAt": $0.openedAt] }, forKey: Self.key)
    }
}

/// A project to be made, as typed.
struct NewProject: Equatable {
    var name = ""
    /// Separated by commas or spaces.
    var hosts = ""

    private var trimmed: String {
        name.trimmingCharacters(in: .whitespaces)
    }

    /// Whether the name can be that of a folder.
    var valid: Bool {
        !trimmed.isEmpty && !trimmed.hasPrefix(".") && !trimmed.contains("/") && !trimmed.contains(":")
    }

    var hostList: [String] {
        hosts.split { $0 == "," || $0.isWhitespace }.map(String.init)
    }

    func folder(in home: URL) -> URL {
        home
            .appending(path: "Mockeca", directoryHint: .isDirectory)
            .appending(path: "\(valid ? trimmed : "new-project").mockeca", directoryHint: .isDirectory)
    }
}
