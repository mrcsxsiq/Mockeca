import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The popup is laid out with what is held.
@MainActor
struct PopupViewTests {
    private let fixture = PopupTests()

    private func texts(in view: NSView) -> [String] {
        let own = (view as? NSTextView)?.string ?? (view as? NSTextField)?.stringValue
        return [own].compactMap(\.self) + view.subviews.flatMap { texts(in: $0) }
    }

    private func shown(_ held: HeldRequest, until text: String) async throws -> [String] {
        let popup = BreakpointPopup(
            held: held,
            device: "iPhone 15",
            waiting: 2,
            actions: fixture.actions(PopupTests.Sent()),
            stopsAtResponse: false
        )
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 740, height: 580),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: popup)
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)
        for _ in 0 ..< 500 where !texts(in: content).contains(text) {
            try await Task.sleep(for: .milliseconds(20))
        }
        return texts(in: content)
    }

    @Test func thePopupShowsTheRequestThatIsHeld() async throws {
        let texts = try await shown(fixture.held, until: PopupTests.order)
        #expect(texts.contains(PopupTests.order))
        #expect(texts.contains("/v1/payments?retry=1"))
    }

    @Test func thePopupShowsTheAnswerThatIsHeld() async throws {
        var held = fixture.held
        held.atResponse = true
        let texts = try await shown(held, until: PopupTests.approved)
        #expect(texts.contains(PopupTests.approved))
    }
}
