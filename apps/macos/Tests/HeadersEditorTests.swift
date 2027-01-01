import AppKit
@testable import Mockeca
import SwiftUI
import Testing

@MainActor
struct HeadersEditorTests {
    private final class Headers {
        var lines = [
            HeaderLine(name: "Set-Cookie", value: "a=1"),
            HeaderLine(name: "ETag", value: ""),
            HeaderLine(name: "Set-Cookie", value: "a=1"),
        ]
    }

    private func fields(in view: NSView) -> [NSTextField] {
        view.subviews.flatMap { ($0 as? NSTextField).map { $0.isEditable ? [$0] : [] } ?? fields(in: $0) }
    }

    private func window(_ content: some View) async -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 560, height: 300),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: content)
        window.contentView?.layoutSubtreeIfNeeded()
        try? await Task.sleep(for: .milliseconds(200))
        return window
    }

    @Test func eachLineHasItsNameAndValueInOrder() async throws {
        let headers = Headers()
        let binding = Binding(get: { headers.lines }, set: { headers.lines = $0 })
        let window = await window(HeadersEditor(headers: binding))
        let fields = try fields(in: #require(window.contentView))

        #expect(fields.map(\.stringValue) == ["Set-Cookie", "a=1", "ETag", "", "Set-Cookie", "a=1"])
    }

    @Test func aQuoteIsTypedAsItIs() async throws {
        // As on a Mac set to substitute them. Registered only: nothing is written.
        UserDefaults.standard.register(defaults: [
            "NSAutomaticQuoteSubstitutionEnabled": true,
        ])
        let headers = Headers()
        let binding = Binding(get: { headers.lines }, set: { headers.lines = $0 })
        let window = await window(HeadersEditor(headers: binding))
        let field = try fields(in: #require(window.contentView))[3]

        #expect(window.makeFirstResponder(field))
        let editor = try #require(field.currentEditor() as? NSTextView)
        #expect(!editor.isAutomaticQuoteSubstitutionEnabled)

        editor.insertText(#"W/"7""#, replacementRange: editor.selectedRange())
        #expect(headers.lines.map(\.value) == ["a=1", #"W/"7""#, "a=1"])
        #expect(headers.lines.map(\.name) == ["Set-Cookie", "ETag", "Set-Cookie"])
    }

    @Test func linesWithTheSameNameAndValueAreStillTwoLines() {
        let headers = Headers()

        #expect(headers.lines[0].id != headers.lines[2].id)
        #expect(headers.lines[0] != headers.lines[2])
    }
}
