import Foundation
@testable import Mockeca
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
