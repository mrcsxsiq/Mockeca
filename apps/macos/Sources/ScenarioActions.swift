/// What the table of the scenarios reads from the project and writes to it.
@MainActor
struct ScenarioActions {
    var list: () async -> [ScenarioDetails]
    var endpoints: () async -> [EndpointInfo]
    var rules: () async -> [RuleDetails]
    /// Returns the name the scenario got.
    var create: (_ name: String) async -> String?
    var duplicate: (_ original: String, _ name: String) async -> String?
    /// `nil` when it was written; else why it was not.
    var change: (_ name: String, ScenarioDetails) async -> String?
    var remove: (_ name: String) async -> Void
    /// Turns a scenario on, or none.
    var activate: (_ name: String?) -> Void
    var copy: (_ text: String) -> Void

    static let none = ScenarioActions(
        list: { [] },
        endpoints: { [] },
        rules: { [] },
        create: { _ in nil },
        duplicate: { _, _ in nil },
        change: { _, _ in nil },
        remove: { _ in },
        activate: { _ in },
        copy: { _ in }
    )
}
