/// What the screen of the rules reads from the project and writes to it.
@MainActor
struct RuleActions {
    var list: () async -> [RuleDetails]
    /// Adds a rule, which is off, and returns its id.
    var create: () async -> String?
    /// `nil` when it was written; else why it was not.
    var change: (RuleDetails) async -> String?
    /// Moves a rule so that `to` of the others come before it.
    var move: (_ id: String, _ to: Int) async -> Void
    /// `nil` when it was removed; else why it was not.
    var remove: (_ id: String) async -> String?
    /// What a rule would do with a captured request.
    var test: (RuleDetails, _ request: UInt64) async -> RuleTrial?

    static let none = RuleActions(
        list: { [] },
        create: { nil },
        change: { _ in nil },
        move: { _, _ in },
        remove: { _ in nil },
        test: { _, _ in nil }
    )
}
