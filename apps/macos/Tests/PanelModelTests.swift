import AppKit
@testable import Mockeca
import SwiftUI
import Testing

@MainActor
struct PanelModelTests {
    private let project = FakeEndpoints()

    /// Five endpoints, of which the third and the fifth are mocked.
    private func endpoints() throws -> [EndpointInfo] {
        let base = try #require(project.endpoints.first)
        return (1 ... 5).map { number in
            var endpoint = base
            endpoint.id = "e\(number)"
            endpoint.request.path = "/v1/\(number)"
            endpoint.mocks = [MockChoice(id: "empty", name: "Empty list", status: 200)]
            endpoint.answer = number == 3 || number == 5 ? .mock(id: "empty") : .real
            return endpoint
        }
    }

    private func loaded(recent: [UInt64]) async throws -> PanelModel {
        let all = try endpoints()
        let model = PanelModel()
        model.actions.endpoints = { all }
        model.actions.endpoint = { request in request == 9 ? nil : "e\(request)" }
        model.actions.scenarios = {
            [ScenarioDetails(
                name: "Down",
                choices: ["e1": .noConnection, "e2": .serverError, "e3": .breakpoint, "e4": .mock(id: "empty")],
                unmatched: .pass,
                rules: .project
            )]
        }
        await model.load(recent: recent)
        return model
    }

    @Test func thoseJustCalledComeFirstAndThenThoseMocked() async throws {
        let model = try await loaded(recent: [4, 9, 4, 1])
        #expect(model.endpoints.map(\.id) == ["e4", "e1", "e3", "e5"])

        let full = try await loaded(recent: [1, 2, 3, 4, 5])
        #expect(full.endpoints.map(\.id) == ["e1", "e2", "e3", "e4"])
    }

    @Test func theScenarioThatIsOnSaysWhoAnswers() async throws {
        let model = try await loaded(recent: [1, 2, 3, 4, 5])
        let shown = model.endpoints

        #expect(shown.map { model.answer(of: $0, scenario: nil) } == [.real, .real, .mock(id: "empty"), .real])
        #expect(shown.map { model.answer(of: $0, scenario: "Down") }
            == [.noConnection, .serverError, .breakpoint, .mock(id: "empty")])
        let fifth = try endpoints()[4]
        #expect(model.answer(of: fifth, scenario: "Down") == .real)
    }

    @Test func theChoicesHaveTheOneInUse() async throws {
        let model = try await loaded(recent: [1])
        let endpoint = try #require(model.endpoints.first)
        let titles = { (current: NextAnswer) in
            model.options(for: endpoint, current: current, unmatched: .pass).map(\.title)
        }

        #expect(titles(.real) == ["Real server", "Empty list, 200", "Server error, 500", "Drop connection"])
        #expect(titles(.sequence).last == "Sequence")
        #expect(titles(.unmatched).first == "No mock (pass through)")
        #expect(titles(.breakpoint).last == "Stop and ask")
    }

    @Test func thePanelIsDrawn() async throws {
        let capture = Capture()
        var model = try await loaded(recent: [1, 3])
        try await draw(MenuBarPanel(capture: capture, model: model, openWindow: {}))

        capture.setPaused(true)
        capture.traffic.apply([.request(
            id: 1, method: "GET", scheme: "https", host: "api.example.com", port: nil,
            target: "/v1/orders", via: 9090, from: nil, at: .now
        )])
        model = PanelModel()
        try await draw(MenuBarPanel(capture: capture, model: model, openWindow: {}))
        #expect(model.endpoints.isEmpty)
        #expect(capture.recentRequests == [1])
    }

    private func draw(_ view: some View) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 340, height: 560),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view)
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(200))
    }

    @Test func withNoEngineNothingIsWritten() async {
        let capture = Capture()
        let actions = capture.panelActions

        #expect(await actions.endpoints().isEmpty)
        #expect(await actions.scenarios().isEmpty)
        #expect(await actions.endpoint(1) == nil)
        await actions.answer("get-orders", .real)
        capture.sendEverythingToServer()
        #expect(capture.scenario == nil)
    }
}
