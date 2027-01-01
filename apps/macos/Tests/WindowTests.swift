import AppKit
@testable import Mockeca
import SwiftUI
import Testing

struct UnmatchedChoiceTests {
    @Test(arguments: [UnmatchedPolicy.pass, .error(status: 418), .drop, .breakpoint])
    func aPolicySurvivesThePicker(policy: UnmatchedPolicy) {
        #expect(UnmatchedChoice(policy).policy(status: 418) == policy)
    }

    @Test func theStatusOfTheFieldGoesWithTheError() {
        #expect(UnmatchedChoice.error.policy(status: 404) == .error(status: 404))
    }
}

@MainActor
struct RequestCountTests {
    @Test func hostsThatAreNotReadAreNotRequests() {
        let traffic = TrafficModel()

        traffic.apply([
            .request(
                id: 1,
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/",
                via: 9090,
                at: .now
            ),
            .passedThrough(host: "example.com", listed: false),
            .projectChanged,
        ])

        #expect(traffic.rows.count == 2)
        #expect(traffic.requestCount == 1)
    }
}

@MainActor
struct DetailsPanelTests {
    private func table(in view: NSView) -> NSTableView? {
        if let table = view as? NSTableView, table.numberOfColumns > 3 {
            return table
        }
        return view.subviews.lazy.compactMap { table(in: $0) }.first
    }

    /// SwiftUI lays out and animates on its own time.
    private func wait(for condition: () -> Bool) async throws {
        for _ in 0 ..< 100 where !condition() {
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    @Test func aClickOnARowOpensItsDetailsAndAnotherOneClosesThem() async throws {
        let capture = Capture()
        capture.traffic.apply([
            .request(
                id: 1,
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/v1/orders",
                via: 9090,
                at: .now
            ),
        ])
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1200, height: 600),
            styleMask: [.titled, .resizable],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: MainView(capture: capture).frame(width: 1200, height: 600))
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)
        try await wait { table(in: content)?.numberOfRows == 1 }
        let table = try #require(table(in: content))
        func width() -> CGFloat {
            table.enclosingScrollView?.frame.width ?? 0
        }
        let whole = width()
        let requests = try #require(table as? RequestsTableView)
        // A click selects the row, as the tracking of AppKit would.
        func click() {
            requests.click(0) { table.selectRowIndexes([0], byExtendingSelection: false) }
        }

        click()
        try await wait { width() <= whole - 380 }
        #expect(table.selectedRow == 0)
        #expect(width() <= whole - 380)

        click()
        try await wait { width() == whole }
        #expect(table.selectedRow == -1)
        #expect(width() == whole)
    }
}
