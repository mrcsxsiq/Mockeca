@testable import Mockeca
import Testing

/// What the popup of a held request sends back.
@MainActor
struct PopupTests {
    static let order = #"{"order": 1042, "amount": 58.90}"#

    final class Sent {
        var log: [String] = []
        var changes: RequestChanges?
        var edits: ResponseChanges?
        var answers: [HeldAnswer] = []
    }

    let held = HeldRequest(
        id: 7,
        method: "POST",
        host: "api.example.com",
        path: "/v1/payments?retry=1",
        since: .now
    )

    static let approved = #"{"status": "approved"}"#

    var waiting: AnswerDetails {
        let headers = [
            NameValue(name: "content-type", value: "application/json"),
            NameValue(name: "x-mockeca", value: "Server %C3%A9rror"),
        ]
        let body = BodyText.text(text: Self.approved)
        return AnswerDetails(status: 200, message: MessageDetails(headers: headers, body: body, size: 22))
    }

    func details(body: BodyText = .text(text: order)) -> ExchangeDetails {
        ExchangeDetails(
            request: MessageDetails(
                headers: [NameValue(name: "content-type", value: "application/json")],
                body: body,
                size: 31
            ),
            query: [],
            response: nil,
            server: nil,
            held: waiting,
            protocol: nil,
            serverIp: nil,
            phases: [],
            curl: ""
        )
    }

    var declined: MockDetails {
        MockDetails(
            id: "declined",
            status: 402,
            headers: [NameValue(name: "x-a", value: "1")],
            body: #"{"status": "declined"}"#,
            file: nil,
            failure: false,
            once: false
        )
    }

    var next: NextTime {
        NextTime(
            endpoint: "post-payments",
            answer: .mock(id: "declined"),
            mocks: [MockChoice(id: "declined", name: "Card declined", status: 402)],
            once: false,
            delayMs: 0,
            unmatched: .pass
        )
    }

    func actions(_ sent: Sent, body: BodyText = .text(text: order)) -> PopupActions {
        let details = details(body: body)
        let next = next
        let declined = declined
        return PopupActions(
            details: { _ in details },
            next: { _ in next },
            mock: { _ in declined },
            serverError: { serverErrorResponse() },
            resume: { sent.log.append("resume") },
            change: { sent.changes = $0 },
            changeResponse: { sent.edits = $0 },
            answer: { sent.answers.append($0) },
            abort: { sent.log.append("abort") },
            saveMock: { name, status, _, _ in sent.log.append("save \(name) \(status)") },
            removeBreakpoint: { sent.log.append("remove") },
            resumeOthers: { sent.log.append("others") },
            dismiss: { sent.log.append("dismiss") }
        )
    }

    private func model(_ sent: Sent, body: BodyText = .text(text: order)) async -> PopupModel {
        let model = PopupModel(held: held, actions: actions(sent, body: body), stopsAtResponse: false)
        await model.load()
        return model
    }

    @Test func aRequestLeftAloneJustContinues() async {
        let sent = Sent()
        let model = await model(sent)
        #expect(model.request?.changes == nil)
        await model.send()
        #expect(sent.log == ["resume"])
    }

    @Test func onlyWhatChangedGoesBack() async {
        let sent = Sent()
        let model = await model(sent)
        model.request?.target = "/v1/payments"
        model.request?.stopAtResponse = true
        await model.send()
        #expect(sent.changes == RequestChanges(
            method: nil,
            target: "/v1/payments",
            headers: nil,
            body: nil,
            stopResponse: true
        ))
    }

    @Test func stoppingAtTheResponseAloneIsNoEdit() async {
        let model = await model(Sent())
        model.request?.stopAtResponse = true
        #expect(model.request?.edited == false)
        model.request?.body = "{}"
        #expect(model.request?.edited == true)
    }

    @Test func aBodyThatIsNotTextIsNeverSent() async {
        let model = await model(Sent(), body: .binary)
        model.request?.method = "PUT"
        #expect(model.request?.fixedBody == .binary)
        #expect(model.request?.changes?.body == nil)
    }

    @Test func aReadyAnswerGoesAsItIs() async throws {
        let sent = Sent()
        let model = await model(sent)
        #expect(model.ready.map(\.name) == ["Card declined", "Server error", "No connection"])
        #expect(model.answerer.name == "Card declined")
        try model.use(#require(model.ready.first))
        let mock = MockRef(endpoint: "post-payments", mock: "declined")
        #expect(sent.answers == [.mock(mock: mock, edited: nil)])
    }

    @Test func anEditedMockIsReturnedAndKeptWhenAsked() async throws {
        let sent = Sent()
        let model = await model(sent)
        try await model.edit(#require(model.ready.first))
        model.response?.status = "409"
        model.saveAsMock = true
        model.removeBreakpoint = true
        await model.send()

        var edited = declined
        edited.status = 409
        let mock = MockRef(endpoint: "post-payments", mock: "declined")
        #expect(sent.answers == [.mock(mock: mock, edited: edited)])
        #expect(sent.log == ["remove", "save Card declined (edited) 409"])
    }

    @Test func aTypedResponseNeedsAStatus() async {
        let sent = Sent()
        let model = await model(sent)
        model.typeJSON()
        model.response?.status = "9"
        await model.send()
        #expect(sent.answers.isEmpty)

        model.response?.status = "201"
        model.response?.body = "{}"
        await model.send()
        let json = NameValue(name: "Content-Type", value: "application/json; charset=utf-8")
        #expect(sent.answers == [.typed(status: 201, headers: [json], body: "{}")])

        model.back()
        #expect(model.response == nil)
        model.abort()
        #expect(sent.log == ["abort"])
    }

    @Test func theServerErrorCanBeEditedToo() async throws {
        let model = await model(Sent())
        let error = try #require(model.ready.first { $0.kind == .serverError })
        await model.edit(error)
        #expect(model.response?.status == "500")
        #expect(model.response?.body.isEmpty == false)
    }

    @Test func continueAllSendsThisOneAsItIsOnScreenAndTheOthersAsTheyAre() async {
        let sent = Sent()
        let model = await model(sent)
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
                    at: .now
                ),
                .held(id: id, atResponse: false, removable: true),
            ])
        }
        traffic.apply([.gaveUp(id: 3)])

        // Oldest first.
        #expect(traffic.held.map(\.id) == [1, 2, 3])
        #expect(traffic.waiting(besides: 1).map(\.id) == [2])
    }

    private func answerModel(_ sent: Sent) async -> PopupModel {
        var held = held
        held.atResponse = true
        let model = PopupModel(held: held, actions: actions(sent), stopsAtResponse: false)
        await model.load()
        return model
    }

    @Test func anAnswerLeftAloneJustContinues() async {
        let sent = Sent()
        let model = await answerModel(sent)
        #expect(model.answer?.body == Self.approved)
        #expect(model.answerer == ("Server érror", true))
        #expect(!model.edited)
        await model.send()
        #expect(sent.log == ["resume"])
    }

    @Test func onlyWhatChangedOfAnAnswerGoesBack() async {
        let sent = Sent()
        let model = await answerModel(sent)
        model.answer?.status = "40"
        #expect(!model.canSend)
        await model.send()
        #expect(sent.log.isEmpty)

        model.answer?.status = "409"
        #expect(model.edited)
        await model.send()
        #expect(sent.edits == ResponseChanges(status: 409, headers: nil, body: nil))
    }
}
