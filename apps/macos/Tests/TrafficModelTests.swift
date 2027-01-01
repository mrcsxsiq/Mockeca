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
}
