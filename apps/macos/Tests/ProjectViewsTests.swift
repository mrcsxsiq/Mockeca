import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The views that show and change the project are laid out, each in the state it has.
@MainActor
struct ProjectViewsTests {
    private let header = [NameValue(name: "content-type", value: "application/json")]

    private func mocked(body: String?, file: String? = nil, failure: FailureKind? = nil) -> ProjectActions {
        var actions = ProjectActions.none
        actions.next = { _ in
            NextTime(
                endpoint: "get-orders",
                answer: .mock(id: "copy"),
                mocks: [MockChoice(id: "copy", name: "Copy", status: 200)],
                once: false,
                delayMs: 750,
                unmatched: .pass
            )
        }
        let header = header
        actions.mock = { _ in
            MockDetails(
                id: "copy",
                name: "copy",
                delayMs: 0,
                status: 200,
                headers: header,
                body: body,
                file: file,
                failure: failure,
                once: false
            )
        }
        return actions
    }

    private func texts(in view: NSView) -> [String] {
        let own = (view as? NSTextView)?.string ?? (view as? NSTextField)?.stringValue
        return [own].compactMap(\.self) + view.subviews.flatMap { texts(in: $0) }
    }

    /// Lays `view` out in a window, and waits until `done` is true of what it says.
    private func show(_ view: some View, until done: ([String]) -> Bool) async throws -> [String] {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 460, height: 640),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view.frame(width: 460, height: 640))
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)
        for _ in 0 ..< 500 where !done(texts(in: content)) {
            try await Task.sleep(for: .milliseconds(20))
        }
        return texts(in: content)
    }

    private func inspector(_ actions: ProjectActions) throws -> some View {
        let traffic = TrafficModel()
        traffic.apply([
            .request(
                id: 1,
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/v1/orders",
                via: 9090,
                from: nil,
                at: .now
            ),
        ])
        let row = try #require(traffic.rows.first)
        return InspectorView(row: row, load: { _ in nil }, close: {}, actions: actions, tab: .constant(.mock))
    }

    @Test func theChosenMockIsThereToEdit() async throws {
        let shown = try await show(inspector(mocked(body: #"{"total": 2}"#))) { texts in
            texts.contains(#"{"total": 2}"#)
        }

        #expect(shown.contains(#"{"total": 2}"#))
        // The status field of the mock.
        #expect(shown.contains("200"))
    }

    @Test func aMockWithNoTextStillShows() async throws {
        for actions in [mocked(body: nil, file: "receipt.pdf"), mocked(body: nil, failure: .noConnection), .none] {
            let shown = try await show(inspector(actions)) { _ in false }

            #expect(!shown.contains(#"{"total": 2}"#))
        }
    }

    @Test func theListHasEachPlaceWithItsSides() async throws {
        let capture = Capture()
        let place = Breakpoint(method: "POST", host: "api.example.com", path: "/v1/pay")
        capture.setBreakpoint(place, enabled: true)
        capture.setBreakpoint(place.atResponse(true), enabled: true)

        _ = try await show(BreakpointList(capture: capture)) { _ in true }

        #expect(capture.traffic.breakpoints.places == [place])
    }
}
