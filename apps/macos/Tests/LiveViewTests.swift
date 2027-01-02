import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The live messages screen is laid out in each of its states.
@MainActor
struct LiveViewTests {
    private let fixture = LiveModelTests()

    private func tables(in view: NSView) -> [NSTableView] {
        let own = (view as? NSTableView).map { [$0] } ?? []
        return own + view.subviews.flatMap { tables(in: $0) }
    }

    /// Lays the screen out and, when there are connections, waits for a row of each message.
    private func laidOut(_ model: LiveModel) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 700),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: LiveView(model: model))
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)
        let messages = model.current?.messages.count
        for _ in 0 ..< 100 where !tables(in: content).contains(where: { $0.numberOfRows == messages }) {
            try await Task.sleep(for: .milliseconds(20))
        }
        window.layoutIfNeeded()
        if let messages {
            #expect(tables(in: content).contains { $0.numberOfRows == messages })
        } else {
            #expect(tables(in: content).isEmpty)
        }
    }

    @Test func eachStateOfTheScreenIsLaidOut() async throws {
        try await laidOut(LiveModel())

        let model = fixture.model()
        try await laidOut(model)

        model.apply([
            fixture.message(1, #"{"type":"subscribed"}"#),
            fixture.message(2, #"{"type":"delay"}"#, simulated: true),
            .message(
                id: 1, seq: 3, toApp: false, at: Date(), size: 3, text: false, preview: "",
                held: false, simulated: false
            ),
        ])
        try await laidOut(model)

        model.apply([fixture.message(4, #"{"type":"delivered"}"#, held: true)])
        model.selectedMessage = 4
        try await laidOut(model)

        model.compose()
        try await laidOut(model)

        model.draft = nil
        model.apply([.closed(id: 1)])
        try await laidOut(model)
    }
}
