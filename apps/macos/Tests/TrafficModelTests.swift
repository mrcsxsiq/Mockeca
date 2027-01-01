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
            at: .now
        )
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

    @Test func clearingForgetsTheRows() {
        let traffic = TrafficModel()
        traffic.apply([request(1)])

        traffic.clear()
        traffic.apply([.response(id: 1, status: 200), request(2)])

        #expect(traffic.rows.map(\.outcome) == [.waiting])
    }

    @Test func aHeldRequestWaitsForTheUser() {
        let traffic = TrafficModel()

        traffic.apply([request(1), .held(id: 1), request(2), .held(id: 2)])
        #expect(traffic.held.map(\.id) == [1, 2])
        #expect(traffic.rows.map(\.outcome) == [.held, .held])

        traffic.release(1)
        traffic.apply([.answered(id: 1, status: 418)])

        #expect(traffic.held.map(\.id) == [2])
        #expect(traffic.rows.map(\.outcome) == [.mocked(418), .held])
    }

    @Test func aRequestTheAppGaveUpOnStaysUntilClosed() {
        let traffic = TrafficModel()

        traffic.apply([request(1), .held(id: 1), .gaveUp(id: 1)])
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
