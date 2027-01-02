import Foundation

/// A rule as the editor holds it: each line keeps its identity, and what it does not use, while
/// it is typed in.
struct RuleDraft: Equatable {
    struct Condition: Equatable, Identifiable {
        var id = UUID()
        var startsGroup = false
        var field = RuleField.status
        var name = ""
        var comparison = RuleOp.is
        var value = "200"
    }

    enum Kind: CaseIterable {
        case setStatus, replaceBody, changeField, wait, drop, breakpoint
    }

    struct Action: Equatable, Identifiable {
        var id = UUID()
        var kind = Kind.wait
        var status = 500
        var body = "{}"
        var field = ""
        var value = "null"
        var seconds = 2
    }

    /// Why what was typed cannot be written.
    enum Problem: Equatable {
        case path, name, status
    }

    let id: String
    var name: String
    var enabled: Bool
    /// Empty for any method.
    var method: String
    var path: String
    var conditions: [Condition]
    var actions: [Action]

    init(_ rule: RuleDetails) {
        id = rule.id
        name = rule.name
        enabled = rule.enabled
        method = rule.method ?? ""
        path = rule.path
        conditions = rule.conditions.map {
            Condition(
                startsGroup: $0.startsGroup,
                field: $0.field,
                name: $0.name,
                comparison: $0.comparison,
                value: $0.value
            )
        }
        actions = rule.actions.map(Action.init)
    }

    var details: RuleDetails {
        RuleDetails(
            id: id,
            name: name,
            enabled: enabled,
            method: method.isEmpty ? nil : method,
            path: path.trimmingCharacters(in: .whitespaces),
            conditions: conditions.map { line in
                RuleCondition(
                    startsGroup: line.startsGroup,
                    field: line.field,
                    name: line.field.takesName ? line.name.trimmingCharacters(in: .whitespaces) : "",
                    comparison: line.comparison,
                    value: line.comparison.takesValue ? line.value : ""
                )
            },
            actions: actions.map(\.action)
        )
    }

    var problem: Problem? {
        if path.trimmingCharacters(in: .whitespaces).isEmpty {
            return .path
        }
        let unnamed = conditions.contains { line in
            line.field.takesName && line.name.trimmingCharacters(in: .whitespaces).isEmpty
        }
        if unnamed {
            return .name
        }
        let outside = actions.contains { $0.kind == .setStatus && !(100 ... 599).contains($0.status) }
        return outside ? .status : nil
    }
}

extension RuleDraft.Action {
    init(_ action: RuleAction) {
        switch action {
        case let .setStatus(status):
            kind = .setStatus
            self.status = Int(status)
        case let .replaceBody(text):
            kind = .replaceBody
            body = text
        case let .changeField(path, value):
            kind = .changeField
            field = path
            self.value = value
        case let .wait(seconds):
            kind = .wait
            self.seconds = Int(seconds)
        case .drop:
            kind = .drop
        case .breakpoint:
            kind = .breakpoint
        }
    }

    var action: RuleAction {
        switch kind {
        case .setStatus: .setStatus(status: UInt16(clamping: status))
        case .replaceBody: .replaceBody(text: body)
        case .changeField: .changeField(path: field, value: value)
        case .wait: .wait(seconds: UInt32(clamping: seconds))
        case .drop: .drop
        case .breakpoint: .breakpoint
        }
    }
}
