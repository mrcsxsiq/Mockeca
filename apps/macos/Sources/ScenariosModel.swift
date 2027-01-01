import Foundation
import Observation

/// The scenarios of the project, and what they choose from.
@MainActor @Observable
final class ScenariosModel {
    var actions = ScenarioActions.none
    private(set) var scenarios: [ScenarioDetails] = []
    private(set) var endpoints: [EndpointInfo] = []
    private(set) var rules: [RuleDetails] = []
    /// Why the last change was not written.
    var problem: String?

    func load() async {
        scenarios = await actions.list()
        endpoints = await actions.endpoints()
        rules = await actions.rules()
    }

    /// Adds a scenario and turns it on.
    func add() async {
        guard let name = await actions.create(String(localized: "New scenario")) else { return }
        await load()
        actions.activate(name)
    }

    func duplicate(_ original: String) async {
        let name = String(localized: "\(original) (copy)")
        guard let copy = await actions.duplicate(original, name) else { return }
        await load()
        actions.activate(copy)
    }

    func remove(_ name: String) async {
        await actions.remove(name)
        await load()
    }

    /// `false` when the name cannot be used.
    @discardableResult
    func rename(_ name: String, to new: String) async -> Bool {
        let wanted = new.trimmingCharacters(in: .whitespaces)
        guard wanted != name else { return true }
        return await change(name) { $0.name = wanted }
    }

    func set(_ choice: ScenarioChoice, for endpoint: String, in name: String) async {
        await change(name) { scenario in
            scenario.choices[endpoint] = choice == .real ? nil : choice
        }
    }

    func set(rules: ScenarioRules, in name: String) async {
        await change(name) { $0.rules = rules }
    }

    func set(unmatched: UnmatchedPolicy, in name: String) async {
        await change(name) { $0.unmatched = unmatched }
    }

    @discardableResult
    private func change(_ name: String, _ edit: (inout ScenarioDetails) -> Void) async -> Bool {
        guard let index = scenarios.firstIndex(where: { $0.name == name }) else { return false }
        var changed = scenarios[index]
        edit(&changed)
        // Shown at once, and put back when it cannot be written.
        let before = scenarios[index]
        scenarios[index] = changed
        if let refused = await actions.change(name, changed) {
            problem = refused
            if scenarios.indices.contains(index) {
                scenarios[index] = before
            }
            return false
        }
        return true
    }
}

extension ScenarioDetails {
    /// How many of the endpoints it does not leave to the server.
    func mocks(among endpoints: [EndpointInfo]) -> Int {
        endpoints.count { endpoint in
            choices[endpoint.id].map { $0 != .real } ?? false
        }
    }

    /// The command that runs the project in `folder` with this scenario, with no window.
    func command(for folder: URL) -> String {
        let project = Self.word(folder.lastPathComponent, quoted: false)
        return "mockeca run \(project) --scenario \(Self.word(name, quoted: true))"
    }

    /// One word for a shell.
    private static func word(_ text: String, quoted: Bool) -> String {
        let plain = !text.isEmpty && text.allSatisfy { $0.isLetter || $0.isNumber || "._-".contains($0) }
        if plain, !quoted {
            return text
        }
        // Inside double quotes, these still mean something to a shell.
        if !text.contains(where: { "\"$`\\!".contains($0) }) {
            return "\"\(text)\""
        }
        return "'" + text.replacingOccurrences(of: "'", with: #"'\''"#) + "'"
    }
}
