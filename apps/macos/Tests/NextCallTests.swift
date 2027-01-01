@testable import Mockeca
import Testing

@MainActor
struct NextCallTests {
    /// What a project would answer, without an engine.
    @MainActor
    final class Fake {
        var next = NextTime(endpoint: nil, answer: .unmatched, mocks: [], once: false, delayMs: 0, unmatched: .pass)
        var mock = MockDetails(
            id: "copy",
            status: 200,
            headers: [NameValue(name: "content-type", value: "application/json")],
            body: "{}",
            file: nil,
            failure: false,
            once: false
        )
        var written: [MockDetails] = []

        var actions: ProjectActions {
            ProjectActions(
                next: { _ in self.next },
                mock: { _ in self.mock },
                choose: { _, answer in
                    self.next.answer = answer
                    self.next.endpoint = "get-orders"
                },
                setDelay: { _, milliseconds in self.next.delayMs = milliseconds },
                mockResponse: { _, _, _, choose in
                    self.next.endpoint = "get-orders"
                    if choose {
                        self.next.answer = .mock(id: "copy")
                    }
                    return MockRef(endpoint: "get-orders", mock: "copy")
                },
                change: { _, mock in
                    self.mock = mock
                    self.written.append(mock)
                }
            )
        }
    }

    /// Two requests of the same table.
    private func rows() throws -> (first: TrafficRow, second: TrafficRow) {
        let traffic = TrafficModel()
        traffic.apply((1 ... 2).map { id in
            .request(
                id: id,
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/v1/orders",
                via: 9090,
                at: .now
            )
        })
        return try (#require(traffic.rows.first), #require(traffic.rows.last))
    }

    @Test func aMockedResponseIsOpenedForEditing() async throws {
        let fake = Fake()
        let call = NextCall()
        call.actions = fake.actions
        try await call.load(rows().first)
        #expect(call.answer == .unmatched)
        #expect(call.draft == nil)

        #expect(await call.mockResponse(named: "Copy", ofServer: false, choose: true))

        #expect(call.chosenMock == "copy")
        #expect(call.draft?.body == "{}")
        #expect(call.draft?.status == "200")
        #expect(call.draft?.headers.map(\.name) == ["content-type"])
    }

    @Test func onlyWhatWasEditedIsWritten() async throws {
        let fake = Fake()
        fake.next.endpoint = "get-orders"
        fake.next.answer = .mock(id: "copy")
        let call = NextCall()
        call.actions = fake.actions
        try await call.load(rows().first)

        await call.save()
        #expect(fake.written.isEmpty)

        call.draft?.body = #"{"total": 2}"#
        call.draft?.once = true
        await call.save()
        await call.save()

        #expect(fake.written.map(\.body) == [#"{"total": 2}"#])
        #expect(fake.written.map(\.once) == [true])
    }

    @Test func whatIsTypedIsWrittenBeforeAnotherRequestIsShown() async throws {
        let fake = Fake()
        fake.next.endpoint = "get-orders"
        fake.next.answer = .mock(id: "copy")
        let call = NextCall()
        call.actions = fake.actions
        let rows = try rows()
        await call.load(rows.first)
        call.draft?.status = "404"

        await call.load(rows.second)

        #expect(fake.written.map(\.status) == [404])
    }

    @Test func choosingWritesAndReadsItAgain() async throws {
        let fake = Fake()
        let call = NextCall()
        call.actions = fake.actions
        try await call.load(rows().first)

        await call.choose(.real)
        await call.setDelay(500)

        #expect(call.answer == .real)
        #expect(call.next?.delayMs == 500)
    }

    @Test func aStatusOrAHeaderBeingTypedIsLeftAsItWas() {
        let saved = Fake().mock
        var draft = MockDraft(saved)
        draft.status = "4"
        draft.headers.append(HeaderLine(name: " ", value: "half"))
        draft.body = ""

        let details = draft.details(over: saved)

        #expect(details.status == 200)
        #expect(details.headers == saved.headers)
        #expect(details.body == nil)
    }

    @Test func theChoicesAreThoseOfTheEndpointAndTheTwoFailures() {
        #expect(AnswerOption.all(nil).map(\.answer) == [.unmatched, .real, .serverError, .noConnection])

        let next = NextTime(
            endpoint: "get-orders",
            answer: .sequence,
            mocks: [
                MockChoice(id: "empty", name: "Empty list", status: 200),
                MockChoice(id: "server-error", name: "Server error", status: 500),
                MockChoice(id: "drop-connection", name: "Drop connection", status: nil),
            ],
            once: false,
            delayMs: 0,
            unmatched: .error(status: 501)
        )
        let options = AnswerOption.all(next)

        #expect(options.map(\.title) == [
            "No mock (return error 501)",
            "Real server",
            "Empty list, 200",
            "Server error, 500",
            "Drop connection",
            "Sequence",
        ])
    }

    @Test func theDelayInUseIsAmongTheChoices() {
        #expect(Delays.all(including: 0) == [0, 500, 2000, 10000])
        #expect(Delays.all(including: 750) == [0, 500, 750, 2000, 10000])
        #expect(Delays.title(0) == "No delay")
        #expect(Delays.title(2000) == "2 s")
    }

    @Test func aPlaceIsListedOnceWithItsSides() {
        let orders = Breakpoint(method: "GET", host: "api.example.com", path: "/v1/orders")
        let pay = Breakpoint(method: "POST", host: "api.example.com", path: "/v1/pay")
        let set: Set = [orders, orders.atResponse(true), pay.atResponse(true)]

        #expect(set.places == [orders, pay])
        #expect(set.sides(of: orders) == StopSides(request: true, response: true))
        #expect(set.sides(of: pay) == StopSides(response: true))
        #expect(!set.sides(of: Breakpoint(method: "PUT", host: "api.example.com", path: "/v1/pay")).any)
        #expect(BreakpointMark.image(set.sides(of: pay)).size == BreakpointMark.size)
    }

    @Test func theTagOfARowRemovesTheBreakpointsOfBothSides() {
        let capture = Capture()
        let breakpoint = Breakpoint(method: "GET", host: "api.example.com", path: "/v1/orders")
        capture.setBreakpoint(breakpoint.atResponse(true), enabled: true)
        capture.setBreakpoint(breakpoint, enabled: true)
        #expect(capture.traffic.breakpoints.count == 2)

        capture.toggleBreakpoint(breakpoint)
        #expect(capture.traffic.breakpoints.isEmpty)
        capture.toggleBreakpoint(breakpoint)
        #expect(capture.traffic.breakpoints == [breakpoint])
    }
}
