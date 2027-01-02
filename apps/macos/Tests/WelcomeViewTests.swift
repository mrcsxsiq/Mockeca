import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The setup screen is laid out with steps done and to do.
@MainActor
struct WelcomeViewTests {
    private func laidOut(_ model: SetupModel) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 640, height: 500),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: WelcomeView(model: model, createProject: {}))
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(100))
        window.layoutIfNeeded()
        #expect(window.contentView?.fittingSize == NSSize(width: 640, height: 500))
    }

    @Test func theScreenKeepsItsSizeWithStepsLeftAndWithAllDone() async throws {
        let name = "welcome-\(UUID().uuidString)"
        let model = try SetupModel(defaults: #require(UserDefaults(suiteName: name)))
        model.actions = SetupActions(
            trusted: { true },
            trust: { true },
            reachDevices: {},
            notificationsAllowed: { false },
            allowNotifications: { true }
        )
        await model.start()

        try await laidOut(model)

        await model.run(.localNetwork)
        await model.run(.notifications)

        try await laidOut(model)
    }
}
