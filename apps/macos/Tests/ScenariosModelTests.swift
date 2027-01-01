import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The scenarios of a project, as the engine would keep them.
@MainActor
private final class FakeScenarios {
    let endpoints: [EndpointInfo]
    var scenarios = [
        ScenarioDetails(
            name: "New user",
            choices: ["get-orders": .mock(id: "empty"), "gone": .serverError],
            unmatched: .pass,
            rules: .project
        ),
        ScenarioDetails(
            name: "Down",
            choices: ["get-orders": .noConnection],
            unmatched: .error(status: 503),
            rules: .off
        ),
    ]
    var active: String?
    var copied: [String] = []
    var refusal: String?

    init(endpoints: [EndpointInfo]) {
        self.endpoints = endpoints
    }

    var actions: ScenarioActions {
        ScenarioActions(
            list: { self.scenarios },
            endpoints: { self.endpoints },
            rules: {
                [RuleDetails(id: "rule-1", name: "Catalog down", enabled: true, method: nil, path: "*",
                             conditions: [], actions: [])]
            },
            create: { name in
                self.scenarios.append(ScenarioDetails(name: name, choices: [:], unmatched: .pass, rules: .project))
                return name
            },
            duplicate: { original, name in
                guard var copy = self.scenarios.first(where: { $0.name == original }) else { return nil }
                copy.name = name
                self.scenarios.append(copy)
                return name
            },
            change: { name, scenario in
                guard self.refusal == nil else { return self.refusal }
                if let index = self.scenarios.firstIndex(where: { $0.name == name }) {
                    self.scenarios[index] = scenario
                }
                return nil
            },
            remove: { name in self.scenarios.removeAll { $0.name == name } },
            activate: { self.active = $0 },
            copy: { self.copied.append($0) }
        )
    }
}

@MainActor
struct ScenariosModelTests {
    private let project = FakeScenarios(endpoints: FakeEndpoints().endpoints)

    private func loaded() async -> ScenariosModel {
        let model = ScenariosModel()
        model.actions = project.actions
        await model.load()
        return model
    }

    @Test func aCellChangesWhoAnswers() async throws {
        let model = await loaded()
        let endpoint = try #require(model.endpoints.first?.id)

        await model.set(.breakpoint, for: endpoint, in: "New user")
        #expect(project.scenarios[0].choices[endpoint] == .breakpoint)
        // The server is what an endpoint left alone means.
        await model.set(.real, for: endpoint, in: "New user")
        #expect(project.scenarios[0].choices[endpoint] == nil)

        await model.set(rules: .only(id: "rule-1"), in: "New user")
        await model.set(unmatched: .drop, in: "New user")
        #expect(project.scenarios[0].rules == .only(id: "rule-1"))
        #expect(project.scenarios[0].unmatched == .drop)
        #expect(model.scenarios == project.scenarios)
    }

    @Test func aRefusedChangeIsPutBackAndSaid() async {
        let model = await loaded()
        project.refusal = "there is already a scenario named `Down`"

        let renamed = await model.rename("New user", to: "Down")

        #expect(!renamed)
        #expect(model.problem == project.refusal)
        #expect(model.scenarios == project.scenarios)
        // Nothing to change is not refused.
        #expect(await model.rename("New user", to: " New user "))
        #expect(await !model.rename("Nothing", to: "Something"))
    }

    @Test func aScenarioIsAddedCopiedAndRemoved() async {
        let model = await loaded()

        await model.add()
        #expect(project.active == "New scenario")
        await model.duplicate("Down")
        #expect(project.active == "Down (copy)")
        await model.remove("Down")

        #expect(model.scenarios.map(\.name) == ["New user", "New scenario", "Down (copy)"])
        #expect(await model.rename("New scenario", to: "Slow"))
        #expect(model.scenarios[1].name == "Slow")
    }

    @Test func aScenarioCountsItsMocksAndSaysItsCommand() async {
        let model = await loaded()
        // An endpoint that is gone does not count.
        #expect(model.scenarios[0].mocks(among: model.endpoints) == 1)

        let folder = URL(filePath: "/tmp/CornerMarket.mockeca")
        var scenario = model.scenarios[0]
        #expect(scenario.command(for: folder) == "mockeca run CornerMarket.mockeca --scenario \"New user\"")
        scenario.name = "It's $5"
        #expect(scenario.command(for: URL(filePath: "/tmp/My Shop.mockeca"))
            == #"mockeca run "My Shop.mockeca" --scenario 'It'\''s $5'"#)
    }

    @Test func theTableIsDrawn() async throws {
        let model = await loaded()
        let folder = URL(filePath: "/tmp/CornerMarket.mockeca")
        try await draw(screen(model, folder: folder, active: "New user"))
        try await draw(screen(model, folder: folder, active: nil))
        try await draw(screen(ScenariosModel(), folder: folder, active: nil))
        try await draw(screen(ScenariosModel(), folder: nil, active: nil))
        try await draw(ScenarioBar(model: model, scenario: model.scenarios[0], folder: folder))
        #expect(project.scenarios.count == 2)
    }

    private func screen(_ model: ScenariosModel, folder: URL?, active: String?) -> some View {
        ScenariosView(model: model, folder: folder, active: active, reload: "", openProjects: {})
    }

    private func draw(_ view: some View) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1230, height: 740),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view.frame(width: 1230, height: 740))
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(200))
    }

    @Test func withNoEngineNothingIsWritten() async {
        let actions = Capture().scenarioActions
        let scenario = project.scenarios[0]

        #expect(await actions.list().isEmpty)
        #expect(await actions.endpoints().isEmpty)
        #expect(await actions.rules().isEmpty)
        #expect(await actions.create("New") == nil)
        #expect(await actions.duplicate("New", "Copy") == nil)
        #expect(await actions.change("New", scenario) == "The proxy is not running.")
        await actions.remove("New")
        actions.activate(nil)
    }
}
