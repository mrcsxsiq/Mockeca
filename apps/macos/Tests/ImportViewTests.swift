import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The import sheet is laid out empty, with a file and with a command.
@MainActor
struct ImportViewTests {
    private let fixture = ImportModelTests()

    private func tables(in view: NSView) -> [NSTableView] {
        let own = (view as? NSTableView).map { [$0] } ?? []
        return own + view.subviews.flatMap { tables(in: $0) }
    }

    private func laidOut(_ model: ImportModel) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 720, height: 600),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: ImportView(model: model, project: "Corner Market") {})
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)
        let rows = model.items.count
        for _ in 0 ..< 100 where !tables(in: content).contains(where: { $0.numberOfRows == rows }) && rows > 0 {
            try await Task.sleep(for: .milliseconds(20))
        }
        window.layoutIfNeeded()
        #expect(tables(in: content).contains { $0.numberOfRows == rows } == (rows > 0))
    }

    @Test func eachStateOfTheSheetIsLaidOut() async throws {
        let model = fixture.model()
        try await laidOut(model)

        let har = FileManager.default.temporaryDirectory.appending(path: "mockeca-view.har")
        try "{}".write(to: har, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: har) }
        await model.read(har)
        try await laidOut(model)

        for format in [ImportSource.postman, .openApi] {
            await model.pick(format)
            try await laidOut(model)
            await model.read(har)
            try await laidOut(model)
        }

        await model.pick(.curl)
        model.command = "curl https://api.example.com/v1/orders"
        await model.refresh()
        try await laidOut(model)
    }
}
