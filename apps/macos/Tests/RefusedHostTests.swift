import Foundation
@testable import Mockeca
import Testing

@MainActor
struct RefusedHostTests {
    private func refusal(trusted: Bool) -> TrafficEvent {
        .refused(host: "payments.example.com", from: "192.0.2.52", via: 9090, trusted: trusted)
    }

    @Test func aRefusedHostShowsOnceAndIsNotARequest() {
        let traffic = TrafficModel()
        traffic.name(address: "192.0.2.52", "iPhone, iOS 26")

        traffic.apply([refusal(trusted: false), refusal(trusted: false)])

        #expect(traffic.rows.map(\.outcome) == [.refused(trusted: false)])
        #expect(traffic.rows.first?.device == "iPhone, iOS 26")
        #expect(traffic.requestCount == 0)

        // Learnt since: the device trusts the certificate, so the app pins.
        traffic.apply([refusal(trusted: true), refusal(trusted: false)])

        #expect(traffic.rows.map(\.outcome) == [.refused(trusted: true)])
    }

    @Test func passingTheHostThroughLeavesARowThatCanBeReadAgain() {
        let traffic = TrafficModel()
        traffic.apply([refusal(trusted: true)])

        #expect(traffic.refusal?.host == "payments.example.com")

        traffic.markPassedThrough(host: "payments.example.com")
        #expect(traffic.refusal == nil)
        #expect(traffic.rows.map(\.outcome) == [.notRead])

        traffic.markRead(host: "payments.example.com")
        #expect(traffic.rows.map(\.outcome) == [.readFromNowOn])

        // Refused again once it is read: a row of its own.
        traffic.apply([refusal(trusted: true)])
        #expect(traffic.rows.map(\.outcome) == [.readFromNowOn, .refused(trusted: true)])
    }

    @Test func aRefusedRowThatIsRemovedShowsAgainWithTheNextRefusal() {
        let traffic = TrafficModel()
        traffic.apply([refusal(trusted: true)])

        traffic.remove(traffic.rows[0].id)
        traffic.apply([refusal(trusted: true)])

        #expect(traffic.rows.count == 1)
    }
}
