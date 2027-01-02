import Foundation

/// The rules, read and written through the engine.
extension Capture {
    var ruleActions: RuleActions {
        RuleActions(
            list: {
                guard let engine = self.engine else { return [] }
                return await Task.detached { engine.rules() }.value
            },
            create: {
                await self.createRule()
            },
            change: { rule in
                await self.refusal { try $0.changeRule(rule: rule) }
            },
            move: { id, place in
                _ = await self.refusal { try $0.moveRule(id: id, to: UInt32(place)) }
            },
            remove: { id in
                await self.refusal { try $0.removeRule(id: id) }
            },
            test: { rule, request in
                guard let engine = self.engine else { return nil }
                return await Task.detached { engine.tryRule(rule: rule, request: request) }.value
            }
        )
    }

    /// Makes a rule for requests like this one and shows it (SPEC section 7). It is off until
    /// the user turns it on.
    func createRule(from row: TrafficRow) async {
        guard let engine, row.request != nil, await hasProject(), let id = await createRule() else { return }
        var rules = await Task.detached { engine.rules() }.value
        guard let index = rules.firstIndex(where: { $0.id == id }) else { return }
        rules[index].method = row.method
        rules[index].path = String(row.path.prefix { $0 != "?" })
        if let status = row.status {
            rules[index].conditions = [
                RuleCondition(
                    startsGroup: false, field: .status, name: "", comparison: .is, value: String(status)
                ),
            ]
        }
        let rule = rules[index]
        _ = await refusal { try $0.changeRule(rule: rule) }
        revealRule = RuleReveal(id: id, request: row.request)
        page = .rules
    }

    private func createRule() async -> String? {
        guard let engine else { return nil }
        let name = String(localized: "New rule")
        let id = await perform { try engine.createRule(name: name) }
        projectWasWritten()
        return id
    }

    /// Writes to the open project. Why it was refused is said on the screen, and not in an
    /// alert, which would come up again at every key.
    private func refusal(_ work: @escaping @Sendable (Engine) throws -> Void) async -> String? {
        guard let engine else { return String(localized: "The proxy is not running.") }
        do {
            try await Task.detached { try work(engine) }.value
            projectWasWritten()
            return nil
        } catch {
            return message(of: error)
        }
    }
}
