import Foundation
@testable import Mockeca
import Testing

@MainActor
struct LogModelTests {
    let start = Date(timeIntervalSince1970: 0)

    func request(_ id: UInt64, _ method: String = "GET", _ target: String = "/v1/orders?token=abc") -> TrafficEvent {
        .request(
            id: id, method: method, scheme: "https", host: "api.example.com", port: nil, target: target,
            via: 9090, from: nil, at: start
        )
    }

    func step(_ id: UInt64, _ step: LogStep, after: UInt64 = 1) -> TrafficEvent {
        .step(id: id, afterMs: after, step: step)
    }

    private func texts(of entry: LogEntry?) -> [String] {
        guard let entry, let request = entry.request else { return [] }
        return request.lines.map { $0.text(of: request, from: "iPhone") }
    }

    @Test func anAnswerOfAMockSaysWhyStepByStepWithoutTheQuery() {
        let model = LogModel()

        model.apply([
            request(1),
            step(1, .host, after: 0),
            step(1, .endpoint(id: "orders")),
            step(1, .requestBreakpoint(stopped: false)),
            step(1, .choice(by: .scenario(name: "Busy"))),
            step(1, .mocked(name: "Empty list")),
            step(1, .rule(name: nil)),
            step(1, .responseBreakpoint(stopped: false)),
            .answered(id: 1, status: 200, by: .mock(name: "Empty list")),
            step(1, .delivered(delayMs: 2000), after: 2003),
            .done(id: 1, durationMs: 2004, size: 10, contentType: nil),
        ])

        let entry = model.entries.first
        #expect(entry?.summary == "GET /v1/orders: 200 from mock Empty list")
        #expect(entry?.why == "Answered by a mock. Nothing reached the server.")
        #expect(entry?.level == .info)
        #expect(entry?.durationText == TrafficRow.durationText(milliseconds: 2004))
        #expect(texts(of: entry) == [
            "Request received from iPhone for api.example.com",
            "Saved endpoint orders",
            "No breakpoint on the request",
            "Scenario Busy chooses",
            "Mock Empty list answers",
            "No rule matched",
            "No breakpoint on the response",
            "The app received 200 after a delay of \(TrafficRow.durationText(milliseconds: 2000))",
        ])
        #expect(model.exported().contains("GET /v1/orders: 200 from mock Empty list"))
        #expect(!model.exported().contains("token"))
    }

    @Test func aRuleThatChangedTheAnswerOfTheServerIsSaid() {
        let model = LogModel()

        model.apply([
            request(1),
            step(1, .choice(by: .unmatched)),
            step(1, .forwarded),
            step(1, .received(status: 200)),
            step(1, .rule(name: "Catalog down")),
            step(1, .changed(status: 500, body: true, waitMs: 0, dropped: false)),
            .answered(id: 1, status: 500, by: .rule(name: "Catalog down")),
            step(1, .delivered(delayMs: 0)),
        ])

        let entry = model.entries.first
        #expect(entry?.summary == "GET /v1/orders: 200 became 500 by rule Catalog down")
        #expect(entry?.why == "The server answered, and a rule changed the response.")
        #expect(texts(of: entry).contains("The rule: status set to 500, body changed"))
        #expect(texts(of: entry).last == "The app received 500")
    }

    @Test func whatWentWrongIsAWarningOrAnErrorAndIsCounted() {
        let model = LogModel()

        model.apply([
            request(1), .gaveUp(id: 1),
            request(2), .failed(id: 2, reason: "connection refused"),
            request(3), .answered(id: 3, status: 501, by: .noMock),
            request(4), .dropped(id: 4, by: .scenario(name: "Offline")),
            .projectProblem(reason: "a file is broken"),
        ], now: start)

        #expect(model.entries.map(\.level) == [.warning, .error, .warning, .info, .warning])
        #expect(model.errors == 1)
        #expect(model.count(.warning) == 3)
        #expect(model.entries[1].why == "The server could not be reached: connection refused")
        #expect(model.entries[3].summary == "GET /v1/orders: connection dropped by scenario Offline")
    }

    @Test func aRefusedCertificateIsSaidOnceAndTheHostCanBePassedThrough() {
        let model = LogModel()
        var passed: [String] = []
        model.actions = LogActions(curl: { _ in nil }, passThrough: { passed.append($0) }, read: { _ in })
        let refused = TrafficEvent.refused(host: "pay.example.com", from: nil, via: 9090, trusted: false)
        let trusted = TrafficEvent.refused(host: "pay.example.com", from: nil, via: 9090, trusted: true)

        model.apply([refused, trusted], now: start)
        model.selected = model.entries.first?.id
        model.fix()
        model.fix()

        #expect(model.entries.count == 1)
        #expect(model.errors == 1)
        #expect(model.entries[0].why.contains("certificate pinning"))
        #expect(model.entries[0].fixText == "Host passes through, not read")
        #expect(passed == ["pay.example.com"])
    }

    @Test func aHostThatIsNotReadOffersToReadItUnlessTheUserListedIt() {
        let model = LogModel()
        var read: [String] = []
        model.actions = LogActions(curl: { _ in nil }, passThrough: { _ in }, read: { read.append($0) })

        model.apply([
            .passedThrough(host: "a.example.com", listed: false),
            .passedThrough(host: "a.example.com", listed: false),
            .passedThrough(host: "b.example.com", listed: true),
            .deviceAsks(address: "192.0.2.7", name: "Device"),
            .deviceAsks(address: "192.0.2.7", name: "iPhone"),
            .deviceJoined(address: "192.0.2.8", name: "iPad"),
            .blocked(host: "c.example.com"),
        ], now: start)
        model.selected = model.entries.first?.id
        model.fix()

        #expect(model.entries.map(\.summary) == [
            "a.example.com passed through, not read",
            "iPhone (192.0.2.7) asks to use the proxy",
            "iPad (192.0.2.8) uses the proxy",
            "A connection to c.example.com was blocked",
        ])
        #expect(read == ["a.example.com"])
    }

    @Test func theLogIsFilteredByLevelAndSearched() {
        let model = LogModel()
        model.listening(on: 9090, now: start)
        model.connected(["Pixel", "iPhone"], now: start)
        model.connected([], now: start)
        model.apply([request(1, "POST", "/v1/payments"), .failed(id: 1, reason: "no route")])

        #expect(model.shown.count == 3)
        model.level = .error
        #expect(model.shown.map(\.title) == ["POST /v1/payments"])
        model.level = nil
        model.search = "pixel"
        #expect(model.shown.map(\.summary) == ["Connected: Pixel, iPhone"])
    }

    @Test func clearingForgetsTheLog() {
        let model = LogModel()
        model.apply([request(1), .failed(id: 1, reason: "no route")])
        model.selected = model.entries.first?.id

        model.cleared()
        model.apply([step(1, .host)])

        #expect(model.entries.isEmpty)
        #expect(model.errors == 0)
        #expect(model.current == nil)
    }

    @Test func theOldestLinesLeaveWhenTheLogIsFull() {
        let model = LogModel()

        model.apply((1 ... UInt64(LogModel.limit + 5)).map { request($0) })
        model.apply([.failed(id: 6, reason: "x"), .failed(id: 1, reason: "gone")])

        #expect(model.entries.count == LogModel.limit)
        #expect(model.entries.first?.request?.id == 6)
        #expect(model.entries.first?.level == .error)
        #expect(model.errors == 1)
    }

    @Test func everyStepAndEveryEndHasWords() {
        let model = LogModel()
        let steps: [LogStep] = [
            .choice(by: .popup), .choice(by: .deviceScenario(name: "Slow")), .choice(by: .endpoint),
            .choice(by: nil), .endpoint(id: nil), .requestBreakpoint(stopped: true),
            .responseBreakpoint(stopped: true), .changed(status: nil, body: false, waitMs: 500, dropped: false),
            .changed(status: nil, body: false, waitMs: 0, dropped: true), .delivered(delayMs: 0),
        ]
        model.apply([request(1)] + steps.map { step(1, $0) })

        #expect(texts(of: model.entries.first).allSatisfy { !$0.isEmpty })
        let ends: [TrafficEvent] = [
            .held(id: 1, atResponse: false, removable: true),
            .stalled(id: 1, by: .mock(name: "Timeout")),
            .response(id: 1, status: 204),
            .answered(id: 1, status: 200, by: .popup),
            .dropped(id: 1, by: .noMock),
        ]
        var said: Set<String> = []
        for end in ends {
            model.apply([end])
            let entry = model.entries[0]
            said.insert("\(entry.summary) \(entry.why)")
        }
        #expect(said.count == ends.count)
    }
}
