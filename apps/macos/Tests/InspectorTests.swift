import AppKit
@testable import Mockeca
import SwiftUI
import Testing

@MainActor
struct InspectorTests {
    private func traffic() -> TrafficModel {
        let traffic = TrafficModel()
        traffic.apply([
            .request(
                id: 7,
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/v1/orders",
                via: 9090,
                from: nil,
                at: Date(timeIntervalSinceReferenceDate: 0)
            ),
            .passedThrough(host: "cdn.example.com", listed: false),
        ])
        return traffic
    }

    private func details(
        status: UInt16? = 200,
        size: UInt64 = 32,
        protocol used: String? = "HTTP/2, TLS 1.3",
        serverIP: String? = "203.0.113.20"
    ) -> ExchangeDetails {
        let none = MessageDetails(headers: [], body: .empty, size: 0)
        return ExchangeDetails(
            request: none,
            query: [],
            response: status.map {
                AnswerDetails(status: $0, message: MessageDetails(headers: [], body: .binary, size: size))
            },
            server: nil,
            held: nil,
            protocol: used,
            serverIp: serverIP,
            phases: [],
            curl: ""
        )
    }

    private func values(_ facts: [Fact]) -> [String] {
        facts.map { "\($0.name): \($0.value)" }
    }

    @Test func aRowKnowsWhatTheEngineCallsItsRequest() {
        let traffic = traffic()

        #expect(traffic.rows.map(\.request) == [7, nil])
        #expect(traffic.row(traffic.rows[0].id)?.path == "/v1/orders")
        #expect(traffic.row(99) == nil)

        traffic.clear()
        #expect(traffic.row(0) == nil)
    }

    @Test func theBarsFollowOneAnother() {
        let bars = TimingBar.bars([
            PhaseDetails(kind: .dns, micros: 400),
            PhaseDetails(kind: .wait, micros: 1500),
            PhaseDetails(kind: .download, micros: 100),
        ])

        #expect(bars.map(\.name) == ["DNS", "Wait", "Download"])
        #expect(bars.map(\.time) == ["<1 ms", "2 ms", "<1 ms"])
        #expect(bars.map(\.start) == [0, 0.2, 0.95])
        #expect(bars.map(\.length) == [0.2, 0.75, 0.05])
        #expect(TimingBar.bars([]).isEmpty)
    }

    @Test func theFactsOfAnAnswerFromTheServer() {
        var row = traffic().rows[0]
        row.outcome = .answered(200)
        row.duration = 184

        #expect(values(row.facts(details(size: 266))) == [
            "Total: 184 ms",
            "Answered by: Server",
            "Protocol: HTTP/2, TLS 1.3",
            "Server IP: 203.0.113.20",
            "Sent: No body",
            "Received: 266 B",
        ])
    }

    @Test func aMockSaysTheServerWasNotCalled() {
        var row = traffic().rows[0]
        row.outcome = .mocked(202, .mock(name: "Ready"))
        row.duration = 3

        #expect(values(row.facts(details(size: 0, protocol: nil, serverIP: nil))) == [
            "Total: 3 ms",
            "Answered by: Ready",
            "Server IP: The server was not called",
            "Sent: No body",
            "Received: No body",
        ])
    }

    @Test func aHeldRequestHasNoSizeYetAndSaysWhy() {
        var row = traffic().rows[0]
        row.outcome = .held

        #expect(values(row.facts(details(status: nil, protocol: nil, serverIP: nil))) == [
            "Total: Stopped at a breakpoint",
            "Sent: No body",
        ])
        #expect(row.noAnswerText == "No response yet. It is stopped at a breakpoint.")
        row.outcome = .failed("connection refused")
        #expect(row.noAnswerText == "connection refused")
    }

    private func textViews(in view: NSView) -> [NSTextView] {
        view.subviews.flatMap { ($0 as? NSTextView).map { [$0] } ?? textViews(in: $0) }
    }

    /// The texts of the editors the inspector shows for one tab.
    private func shown(_ tab: InspectorTab, _ details: ExchangeDetails) async throws -> [NSTextView] {
        var row = traffic().rows[0]
        row.outcome = .answered(200)
        row.duration = 3
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 460, height: 600),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        let inspector = InspectorView(row: row, load: { _ in details }, close: {}, tab: .constant(tab))
        window.contentView = NSHostingView(rootView: inspector)
        let content = try #require(window.contentView)
        for _ in 0 ..< 50 where textViews(in: content).first?.string.isEmpty != false {
            try await Task.sleep(for: .milliseconds(20))
        }
        try await Task.sleep(for: .milliseconds(100))
        return textViews(in: content)
    }

    @Test func theBodyComesIndentedAndCannotBeChanged() async throws {
        var details = details()
        details.response?.message.body = .text(text: #"{"total":0}"#)

        let editors = try await shown(.response, details)

        #expect(editors.map(\.string) == ["{\n  \"total\": 0\n}"])
        #expect(editors.map(\.isEditable) == [false])
    }

    @Test func theCommandIsShownAsItIs() async throws {
        var details = details()
        details.curl = "curl 'https://api.example.com/v1/orders'"

        let editors = try await shown(.curl, details)

        #expect(editors.map(\.string) == [details.curl])
    }
}
