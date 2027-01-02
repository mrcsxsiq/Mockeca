import Foundation
import Observation

/// A captured request a rule can be tried on.
struct RuleSample: Identifiable, Equatable {
    static let kept = 50

    let id: UInt64
    let title: String

    /// The answered requests of the table, the newest first.
    static func latest(of rows: [TrafficRow]) -> [RuleSample] {
        let answered = rows.reversed().lazy.compactMap { row -> RuleSample? in
            guard let request = row.request, let status = row.status, !row.method.isEmpty else { return nil }
            return RuleSample(id: request, title: "\(row.method) \(row.path) · \(status)")
        }
        return Array(answered.prefix(kept))
    }
}

/// A rule made out of a request, to be shown.
struct RuleReveal: Equatable {
    let id: String
    let request: UInt64?
}

/// The rules of the project, the one that is being edited and what the tester says of it.
@MainActor @Observable
final class RulesModel {
    var actions = RuleActions.none
    private(set) var rules: [RuleDetails] = []
    private(set) var selected: String?
    var draft: RuleDraft?
    /// Why the last change was not written.
    private(set) var refusal: String?
    /// Why a rule was not removed.
    var removalRefused: String?
    var samples: [RuleSample] = []
    /// The request the rule is tried on, and what came of it.
    private(set) var tried: UInt64?
    private(set) var trial: RuleTrial?
    /// A rule to show once the list is read.
    var reveal: RuleReveal?

    /// The request the user picked for the tester.
    private var picked: UInt64?
    /// The selected rule as the project has it.
    private var stored: RuleDetails?

    func load() async {
        rules = await actions.list()
        if let reveal, rules.contains(where: { $0.id == reveal.id }) {
            selected = reveal.id
            picked = reveal.request
            self.reveal = nil
        }
        show(rules.first { $0.id == selected } ?? rules.first)
    }

    /// What is being typed stays, unless the project says something else.
    private func show(_ rule: RuleDetails?) {
        guard rule != stored || rule?.id != selected else { return }
        if rule?.id != selected {
            selected = rule?.id
        }
        stored = rule
        draft = rule.map(RuleDraft.init)
        refusal = nil
    }

    func select(_ id: String?) async {
        guard let id, id != selected else { return }
        await save()
        picked = nil
        show(rules.first { $0.id == id })
    }

    /// Writes what was typed, when it can be written.
    func save() async {
        guard let draft, draft.problem == nil else { return }
        let details = draft.details
        guard details != stored else {
            refusal = nil
            return
        }
        // Before writing: the list is read again as soon as the project changes.
        let before = stored
        stored = details
        let refused = await actions.change(details)
        if selected == details.id {
            refusal = refused
            if refused != nil {
                stored = before
            }
        }
        if refused == nil, let index = rules.firstIndex(where: { $0.id == details.id }) {
            rules[index] = details
        }
    }

    func add() async {
        await save()
        guard let id = await actions.create() else { return }
        picked = nil
        selected = id
        stored = nil
        await load()
    }

    /// Turns a rule on or off. What is typed in it and not yet written stays.
    func toggle(_ id: String) async {
        guard var rule = rules.first(where: { $0.id == id }) else { return }
        rule.enabled.toggle()
        if let refused = await actions.change(rule) {
            removalRefused = refused
            return
        }
        if let index = rules.firstIndex(where: { $0.id == id }) {
            rules[index] = rule
        }
        if id == selected {
            stored = rule
            draft?.enabled = rule.enabled
        }
    }

    /// Puts a rule `offset` places down, or up: the first that matches wins.
    func move(_ id: String, by offset: Int) async {
        guard let index = rules.firstIndex(where: { $0.id == id }) else { return }
        let place = index + offset
        guard rules.indices.contains(place) else { return }
        await save()
        await actions.move(id, place)
        await load()
    }

    /// A row dragged in the list, as SwiftUI tells it.
    func move(from offsets: IndexSet, to destination: Int) async {
        guard let from = offsets.first, rules.indices.contains(from) else { return }
        // The engine counts among the others, without the one that moves.
        let place = destination > from ? destination - 1 : destination
        await move(rules[from].id, by: place - from)
    }

    func remove(_ id: String) async {
        await save()
        if let refused = await actions.remove(id) {
            removalRefused = refused
            return
        }
        if id == selected {
            let index = rules.firstIndex { $0.id == id } ?? 0
            rules.removeAll { $0.id == id }
            selected = rules.isEmpty ? nil : rules[min(index, rules.count - 1)].id
            picked = nil
            stored = nil
            draft = nil
        }
        await load()
    }

    func pick(_ request: UInt64) async {
        picked = request
        await tryOut()
    }

    /// Tries the rule on the request the user picked, or else on the newest it matches.
    func tryOut() async {
        guard let rule = draft?.details else {
            (tried, trial) = (nil, nil)
            return
        }
        if let picked, let result = await actions.test(rule, picked) {
            (tried, trial) = (picked, result)
            return
        }
        var newest: (UInt64, RuleTrial)?
        for sample in samples {
            guard let result = await actions.test(rule, sample.id) else { continue }
            guard !Task.isCancelled else { return }
            if result.mismatch == nil {
                (tried, trial) = (sample.id, result)
                return
            }
            if newest == nil {
                newest = (sample.id, result)
            }
        }
        (tried, trial) = (newest?.0, newest?.1)
    }
}
