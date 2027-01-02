import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The log screen is laid out empty, with lines and with one of them explained.
@MainActor
struct LogViewTests {
    private let fixture = LogModelTests()

    private func tables(in view: NSView) -> [NSTableView] {
        let own = (view as? NSTableView).map { [$0] } ?? []
        return own + view.subviews.flatMap { tables(in: $0) }
    }

    private func laidOut(_ model: LogModel) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 700),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: LogView(model: model))
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)
        let rows = model.shown.count
        for _ in 0 ..< 100 where !tables(in: content).contains(where: { $0.numberOfRows == rows }) {
            try await Task.sleep(for: .milliseconds(20))
        }
        window.layoutIfNeeded()
        if model.entries.isEmpty {
            #expect(tables(in: content).isEmpty)
        } else {
            #expect(tables(in: content).contains { $0.numberOfRows == rows })
        }
    }

    @Test func eachStateOfTheScreenIsLaidOut() async throws {
        let model = LogModel()
        try await laidOut(model)

        var asked: [UInt64] = []
        model.actions = LogActions(
            curl: { id in
                asked.append(id)
                return "curl 'https://api.example.com/v1/orders'"
            },
            passThrough: { _ in },
            read: { _ in }
        )
        model.apply([
            fixture.request(1),
            fixture.step(1, .host),
            fixture.step(1, .mocked(name: "Empty list")),
            .answered(id: 1, status: 200, by: .mock(name: "Empty list")),
            .refused(host: "pay.example.com", from: nil, via: 9090, trusted: true),
        ])
        try await laidOut(model)

        model.selected = model.entries.first?.id
        try await laidOut(model)
        // The command of the request is asked for when its line is shown.
        for _ in 0 ..< 100 where asked.isEmpty {
            try await Task.sleep(for: .milliseconds(20))
        }
        model.selected = model.entries.last?.id
        try await laidOut(model)

        #expect(Set(asked) == [1])
    }
}
