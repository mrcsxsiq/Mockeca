@testable import Mockeca
import Testing

/// What happens to the other requests that wait, and to one the app gave up on.
@MainActor
struct PopupQueueTests {
    private let fixture = PopupTests()

    @Test func continueAllSendsThisOneAsItIsOnScreenAndTheOthersAsTheyAre() async {
        let sent = PopupTests.Sent()
        let model = await fixture.model(sent)
        model.request?.method = "PUT"
        model.continueAll()
        #expect(sent.changes?.method == "PUT")
        #expect(sent.log == ["others"])
    }

    @Test func theQueueCountsOnlyThoseTheAppStillWaitsFor() {
        let traffic = TrafficModel()
        for id in UInt64(1) ... 3 {
            traffic.apply([
                .request(
                    id: id,
                    method: "GET",
                    scheme: "https",
                    host: "api.example.com",
                    port: nil,
                    target: "/v1/\(id)",
                    via: 9090,
                    from: nil,
                    at: .now
                ),
                .held(id: id, atResponse: false, removable: true),
            ])
        }
        traffic.apply([.gaveUp(id: 3)])

        #expect(traffic.held.last?.gaveUp == true)
        #expect(traffic.held.last?.waited == 0)
        // Oldest first.
        #expect(traffic.held.map(\.id) == [1, 2, 3])
        #expect(traffic.waiting(besides: 1).map(\.id) == [2])
    }

    @Test func aReadyAnswerPickedTooLateGoesToTheNextTry() async throws {
        let sent = PopupTests.Sent()
        let model = await fixture.model(sent)
        model.appGaveUp()
        try model.use(#require(model.ready.first))
        #expect(sent.answers.isEmpty)
        #expect(sent.nexts == [.mock(mock: MockRef(endpoint: "post-payments", mock: "declined"), edited: nil)])
        #expect(sent.log == ["dismiss"])
    }

    @Test func whatWasTypedStaysForTheNextTry() async {
        let sent = PopupTests.Sent()
        let model = await fixture.answerModel(sent)
        model.answer?.status = "503"
        model.appGaveUp()
        #expect(model.response?.status == "503")
        #expect(model.response?.body == PopupTests.approved)
        model.saveAsMock = true
        await model.send()
        #expect(sent.nexts.count == 1)
        #expect(sent.log.first == "dismiss")
        #expect(sent.log.last?.hasPrefix("save Typed at ") == true)
    }

    @Test func closingWithNothingTypedJustCloses() async {
        let sent = PopupTests.Sent()
        let model = await fixture.model(sent)
        model.appGaveUp()
        await model.send()
        #expect(sent.log == ["dismiss"])
        #expect(sent.nexts.isEmpty)
    }
}
