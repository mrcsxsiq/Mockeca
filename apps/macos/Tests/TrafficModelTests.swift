import Foundation
@testable import Mockeca
import Testing

@MainActor
struct TrafficModelTests {
    private func request(_ id: UInt64) -> TrafficEvent {
        .request(
            id: id,
            method: "GET",
            scheme: "https",
            host: "api.example.com",
            port: nil,
            target: "/v1/orders",
            via: 9090,
            from: nil,
            at: .now
        )
    }

    private func held(_ id: UInt64) -> TrafficEvent {
        .held(id: id, atResponse: false, removable: true)
    }

    @Test func whatTheProjectSimulatesIsNamed() {
        let traffic = TrafficModel()
        let mock = AnsweredBy.mock(name: "Two products")
        let rule = AnsweredBy.rule(name: "Catalog down")

        traffic.apply([request(1), request(2), request(3)])
        traffic.apply([
            .answered(id: 1, status: 200, by: mock),
            .dropped(id: 2, by: rule),
            .stalled(id: 3, by: mock),
        ])
        #expect(traffic.rows.map(\.outcome) == [.mocked(200, mock), .dropped(rule), .stalled(mock)])

        traffic.apply([.gaveUp(id: 3)])
        #expect(traffic.rows.last?.outcome == .gaveUp)
    }

    @Test func aRequestCanBeHeldBeforeTheServerAndWithItsAnswer() {
        let traffic = TrafficModel()

        traffic.apply([request(1), held(1)])
        traffic.release(1)
        traffic.apply([.held(id: 1, atResponse: true, removable: false)])

        #expect(traffic.held.map(\.atResponse) == [true])
        #expect(traffic.held.map(\.removable) == [false])
    }

    @Test func aResponseFillsTheStatusOfItsRequest() {
        let traffic = TrafficModel()

        traffic.apply([request(1), request(2)])
        traffic.apply([.response(id: 1, status: 404), .failed(id: 2, reason: "refused")])

        #expect(traffic.rows.map(\.outcome) == [.answered(404), .failed("refused")])
    }

    @Test func aHostThatIsNotReadShowsOnceAndCanBeRead() {
        let traffic = TrafficModel()
        let passed = TrafficEvent.passedThrough(host: "example.com", listed: false)

        traffic.apply([passed, passed, .passedThrough(host: "gs.apple.com", listed: true)])
        #expect(traffic.rows.map(\.host) == ["example.com"])

        traffic.markRead(host: "example.com")
        #expect(traffic.rows.map(\.outcome) == [.readFromNowOn])
    }

    @Test func theOldestRowsGoAwayPastTheLimit() {
        let traffic = TrafficModel()
        let count = UInt64(TrafficModel.limit) + 5

        traffic.apply((1 ... count).map(request))
        traffic.apply([.response(id: 1, status: 200), .response(id: count, status: 201)])

        #expect(traffic.rows.count == TrafficModel.limit)
        #expect(traffic.rows.first?.outcome == .waiting)
        #expect(traffic.rows.last?.outcome == .answered(201))
    }

    @Test func aSmallerLimitLetsTheOldestGo() {
        let traffic = TrafficModel()
        traffic.apply((1 ... 5).map(request))

        traffic.limit = 2

        #expect(traffic.rows.map(\.request) == [4, 5])
    }

    @Test func clearingForgetsTheRows() {
        let traffic = TrafficModel()
        traffic.apply([request(1)])

        traffic.clear()
        traffic.apply([.response(id: 1, status: 200), request(2)])

        #expect(traffic.rows.map(\.outcome) == [.waiting])
    }

    @Test func aHeldRequestWaitsForTheUser() {
        let traffic = TrafficModel()

        traffic.apply([request(1), held(1), request(2), held(2)])
        #expect(traffic.held.map(\.id) == [1, 2])
        #expect(traffic.rows.map(\.outcome) == [.held, .held])

        traffic.release(1)
        traffic.apply([.answered(id: 1, status: 418, by: .popup)])

        #expect(traffic.held.map(\.id) == [2])
        #expect(traffic.rows.map(\.outcome) == [.mocked(418, .popup), .held])
    }

    @Test func aRequestTheAppGaveUpOnStaysUntilClosed() {
        let traffic = TrafficModel()

        traffic.apply([request(1), held(1), .gaveUp(id: 1)])
        #expect(traffic.held.map(\.gaveUp) == [true])

        traffic.release(1)

        #expect(traffic.held.isEmpty)
        #expect(traffic.rows.map(\.outcome) == [.gaveUp])
    }

    @Test func aBreakpointIgnoresTheQuery() {
        let traffic = TrafficModel()

        traffic.apply([request(1), .passedThrough(host: "example.com", listed: false)])

        #expect(traffic.rows.first?.breakpoint?.path == "/v1/orders")
        #expect(traffic.rows.last?.breakpoint == nil)
    }
}
