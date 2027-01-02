import AppKit

/// The scenarios, read and written through the engine.
extension Capture {
    var scenarioActions: ScenarioActions {
        ScenarioActions(
            list: {
                guard let engine = self.engine else { return [] }
                return await Task.detached { engine.scenarios() }.value
            },
            endpoints: { await self.endpointActions.list() },
            rules: { await self.ruleActions.list() },
            create: { name in
                await self.scenario { try $0.createScenario(name: name) }
            },
            duplicate: { original, name in
                await self.scenario { try $0.duplicateScenario(of: original, name: name) }
            },
            change: { name, scenario in
                await self.change(name, into: scenario)
            },
            remove: { name in
                _ = await self.scenario { try $0.removeScenario(name: name) }
            },
            activate: { self.choose(scenario: $0) },
            copy: { text in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        )
    }

    private func scenario<T: Sendable>(_ work: @escaping @Sendable (Engine) throws -> T) async -> T? {
        guard let engine else { return nil }
        let done = await perform { try work(engine) }
        projectWasWritten()
        return done
    }

    private func change(_ name: String, into scenario: ScenarioDetails) async -> String? {
        guard let engine else { return String(localized: "The proxy is not running.") }
        do {
            try await Task.detached { try engine.changeScenario(name: name, scenario: scenario) }.value
            // Before the project is read again, which turns off a scenario it does not know.
            scenarioWasRenamed(name, to: scenario.name.trimmingCharacters(in: .whitespaces))
            projectWasWritten()
            return nil
        } catch {
            return message(of: error)
        }
    }
}
