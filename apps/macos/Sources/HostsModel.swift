import Foundation
import Observation

/// What the Hosts tab asks of the engine.
@MainActor
struct HostActions {
    var list: () -> [ListedHost]
    /// The hosts the user listed, and those taken off the list Mockeca starts with.
    var set: ([ChosenHost], [String]) -> Void
    /// Lists a host in the open project, or stops to with nil; the reason when it could not.
    var setInProject: (String, HostChoice?) -> String?

    static let none = HostActions(list: { [] }, set: { _, _ in }, setInProject: { _, _ in nil })
}

extension HostChoice {
    private static let names: [(HostChoice, String)] = [
        (.read, "read"),
        (.passThrough, "passThrough"),
        (.block, "block"),
    ]

    var stored: String {
        Self.names.first { $0.0 == self }?.1 ?? "read"
    }

    init?(stored: String) {
        guard let found = Self.names.first(where: { $0.1 == stored }) else { return nil }
        self = found.0
    }
}

/// The listed hosts of the Settings window (screen 27). Those of the user are kept between runs.
@MainActor @Observable
final class HostsModel {
    private enum Key {
        static let chosen = "settings.hosts"
        static let removed = "settings.removedHosts"
    }

    var actions = HostActions.none
    private let defaults: UserDefaults

    private(set) var hosts: [ListedHost] = []
    /// What is in the field of a new host.
    var typed = ""
    private(set) var problem: String?
    private var chosen: [ChosenHost]
    private var removed: [String]

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        let saved = defaults.array(forKey: Key.chosen) as? [[String]] ?? []
        chosen = saved.compactMap { pair in
            guard pair.count == 2, let choice = HostChoice(stored: pair[1]) else { return nil }
            return ChosenHost(pattern: pair[0], choice: choice)
        }
        removed = defaults.stringArray(forKey: Key.removed) ?? []
    }

    /// Reads the list again, as after opening a project.
    func reload() {
        hosts = actions.list()
    }

    /// Puts what the user listed in force.
    func apply() {
        actions.set(chosen, removed)
        reload()
    }

    /// A host read, or passed through, from the window.
    func record(_ pattern: String, _ choice: HostChoice) {
        keep(ChosenHost(pattern: pattern.lowercased(), choice: choice))
        apply()
    }

    func choose(_ choice: HostChoice, for host: ListedHost) {
        // A host of the project is changed in its file, for everyone who has it.
        if host.origin == .project {
            problem = actions.setInProject(host.pattern, choice)
            forget(host.pattern)
        } else {
            problem = nil
            keep(ChosenHost(pattern: host.pattern, choice: choice))
        }
        apply()
    }

    func remove(_ host: ListedHost) {
        problem = nil
        switch host.origin {
        case .project: problem = actions.setInProject(host.pattern, nil)
        case .default: removed.append(host.pattern)
        case .user: break
        }
        forget(host.pattern)
        apply()
    }

    func add() {
        let pattern = typed.trimmingCharacters(in: .whitespaces).lowercased()
        let name = pattern.hasPrefix("*.") ? String(pattern.dropFirst(2)) : pattern
        guard !name.isEmpty, !name.contains(where: { " /*?#@".contains($0) }) else {
            problem = String(localized: "Write a host, such as api.example.com or *.example.com")
            return
        }
        problem = nil
        typed = ""
        removed.removeAll { $0 == pattern }
        record(pattern, .read)
    }

    private func keep(_ host: ChosenHost) {
        chosen.removeAll { $0.pattern == host.pattern }
        chosen.append(host)
        save()
    }

    private func forget(_ pattern: String) {
        chosen.removeAll { $0.pattern == pattern }
        save()
    }

    private func save() {
        defaults.set(chosen.map { [$0.pattern, $0.choice.stored] }, forKey: Key.chosen)
        defaults.set(removed, forKey: Key.removed)
    }
}
