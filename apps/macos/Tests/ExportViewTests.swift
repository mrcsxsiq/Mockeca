import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The export sheet is laid out in each of its formats.
@MainActor
struct ExportViewTests {
    private let fixture = ExportModelTests()

    @Test func eachFormatIsLaidOutWithTheDirectionBesideTheTitle() async throws {
        let model = fixture.model()
        let picker = AnyView(TransferPicker(transfer: .constant(.exporting)))
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 720, height: 600),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(
            rootView: ExportView(model: model, project: "Corner Market", close: {}, accessory: picker)
        )
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)

        for format in [ExportFormat.folder, .har, .openApi] {
            model.format = format
            try await Task.sleep(for: .milliseconds(100))
            window.layoutIfNeeded()
            #expect(content.fittingSize == CGSize(width: 720, height: 600))
        }
    }
}
