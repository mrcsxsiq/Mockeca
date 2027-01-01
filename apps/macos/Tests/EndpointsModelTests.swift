import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// A project with two endpoints, which keeps what the screen writes.
@MainActor
final class FakeEndpoints {
    var endpoints = [
        FakeEndpoints.endpoint("get-orders", "GET", "/v1/orders", answer: .mock(id: "empty")),
        FakeEndpoints.endpoint("post-payments", "POST", "/v1/payments", answer: .real),
    ]
    var mocks: [String: MockDetails] = [
        "empty": FakeEndpoints.details("empty", "Empty list", body: #"{"total": 0}"#),
    ]
    private(set) var written: [String] = []

    static func endpoint(
        _ id: String,
        _ method: String,
        _ path: String,
        answer: NextAnswer,
        matching: MatchBy = .path
    ) -> EndpointInfo {
        EndpointInfo(
            id: id,
            host: nil,
            request: EndpointRequest(
                method: method,
                path: path,
                matching: matching,
                stopsRequest: false,
                stopsResponse: false
            ),
            answer: answer,
            mocks: id == "get-orders" ? [MockChoice(id: "empty", name: "Empty list", status: 200)] : []
        )
    }

    static func details(_ id: String, _ name: String, body: String) -> MockDetails {
        MockDetails(
            id: id,
            name: name,
            delayMs: 0,
            status: 200,
            headers: [NameValue(name: "content-type", value: "application/json")],
            body: body,
            file: nil,
            failure: false,
            once: false
        )
    }

    private func change(_ id: String, _ edit: (inout EndpointInfo) -> Void) {
        guard let index = endpoints.firstIndex(where: { $0.id == id }) else { return }
        edit(&endpoints[index])
    }

    var actions: EndpointActions {
        EndpointActions(
            list: { self.endpoints },
            mock: { self.mocks[$0.mock] },
            change: { id, request in
                self.written.append("change \(id) \(request.path)")
                self.change(id) { $0.request = request }
            },
            answer: { id, answer in
                self.written.append("answer \(id)")
                self.change(id) { $0.answer = answer }
            },
            remove: { id in
                self.written.append("remove \(id)")
                self.endpoints.removeAll { $0.id == id }
            },
            newMock: { endpoint, name in
                self.written.append("new \(endpoint)")
                self.mocks["new"] = Self.details("new", name, body: "{}")
                self.change(endpoint) { $0.mocks.append(MockChoice(id: "new", name: name, status: 200)) }
                return MockRef(endpoint: endpoint, mock: "new")
            },
            changeMock: { endpoint, mock in
                self.written.append("mock \(endpoint) \(mock.id) \(mock.status) \(mock.name)")
                self.mocks[mock.id] = mock
            },
            removeMock: { mock in
                self.written.append("remove mock \(mock.mock)")
                self.mocks[mock.mock] = nil
                self.change(mock.endpoint) { $0.mocks.removeAll { $0.id == mock.mock } }
            }
        )
    }
}

@MainActor
struct EndpointsModelTests {
    private let project = FakeEndpoints()

    private func loaded() async -> EndpointsModel {
        let model = EndpointsModel()
        model.actions = project.actions
        await model.load()
        return model
    }

    @Test func theFirstOfTheListIsShownWithTheResponseInUse() async {
        let model = await loaded()

        #expect(model.groups.map(\.name) == ["Orders", "Payments"])
        #expect(model.selected == "get-orders")
        #expect(model.shown == "empty")
        #expect(model.inUse == "empty")
        #expect(model.draft?.body == #"{"total": 0}"#)
        // Reading it again writes nothing.
        await model.save()
        #expect(project.written.isEmpty)
    }

    @Test func aGroupIsTheFirstWordThatSaysSomething() {
        func group(_ path: String, _ matching: MatchBy = .path) -> String {
            EndpointsModel
                .group(of: FakeEndpoints.endpoint("a", "GET", path, answer: .real, matching: matching).request)
        }
        #expect(group("/api/v2/stores/:id") == "Stores")
        #expect(group("/vouchers") == "Vouchers")
        #expect(group("/:id/*") == "/")
        #expect(group("/graphql", .graphql(operation: "Stores")) == "GraphQL")
    }

    @Test func whatIsTypedIsWrittenBeforeAnotherIsShown() async {
        let model = await loaded()
        model.draft?.status = "404"
        model.draft?.name = "Nothing"

        await model.select(endpoint: "post-payments")

        #expect(project.written == ["mock get-orders empty 404 Nothing"])
        #expect(model.selected == "post-payments")
        // It has no response.
        #expect(model.draft == nil)
        #expect(model.shown == nil)
    }

    @Test func aResponseIsPutInUseAndTakenOut() async {
        let model = await loaded()

        await model.toggleUse()
        #expect(model.inUse == nil)
        #expect(model.endpoint?.answer == .real)
        await model.toggleUse()
        #expect(model.inUse == "empty")
    }

    @Test func aResponseIsAddedAndRemoved() async {
        let model = await loaded()

        await model.addMock(named: "New response")
        #expect(model.shown == "new")
        #expect(model.draft?.name == "New response")
        // The one in use stays.
        #expect(model.inUse == "empty")

        model.draft?.body = "[]"
        await model.remove(mock: "new")
        // What was typed in a response that goes is not written.
        #expect(project.written == ["new get-orders", "remove mock new"])
        #expect(model.shown == "empty")
    }

    @Test func aChangedRequestAndARemovedEndpointAreWritten() async throws {
        let model = await loaded()
        var request = try #require(model.endpoint?.request)
        request.path = "/v2/orders"

        await model.change(request)
        // The same again is not a change.
        await model.change(request)
        await model.remove(endpoint: "get-orders")

        #expect(project.written == ["change get-orders /v2/orders", "remove get-orders"])
        #expect(model.selected == "post-payments")
    }

    @Test func parametersAreWrittenAsOneLine() {
        let params = MatchKind.params(of: " page=2&sort=a=b&&empty")

        #expect(params == [
            NameValue(name: "page", value: "2"),
            NameValue(name: "sort", value: "a=b"),
            NameValue(name: "empty", value: ""),
        ])
        #expect(MatchKind.line(of: params) == "page=2&sort=a=b&empty=")
        for kind in MatchKind.allCases {
            #expect(MatchKind(kind.empty) == kind)
        }
    }

    @Test func aValueStillHiddenIsTold() {
        var draft = MockDraft(FakeEndpoints.details("a", "A", body: "{}"))
        #expect(!ResponseEditor.stillHidden(draft))
        draft.body = #"{"token": "(hidden)"}"#
        #expect(ResponseEditor.stillHidden(draft))
        #expect(ResponseEditor.delays(with: 750) == [0, 500, 750, 2000, 10000])
    }

    private func texts(in view: NSView) -> [String] {
        let own = (view as? NSTextView)?.string ?? (view as? NSTextField)?.stringValue
        return [own].compactMap(\.self) + view.subviews.flatMap { texts(in: $0) }
    }

    /// Every kind of match has its fields, and the response its editor.
    @Test func theScreenShowsTheEndpointAndItsResponse() async throws {
        let matches: [MatchBy] = [
            .path,
            .query(params: [NameValue(name: "page", value: "2")]),
            .body(field: "user.id", value: "7"),
            .graphql(operation: "SearchStores"),
        ]
        for matching in matches {
            project.endpoints[0].request.matching = matching
            let model = await loaded()
            if case .graphql = matching {
                await model.select(endpoint: "get-orders")
            }
            let view = EndpointsView(model: model, hasProject: true, reload: "", openProjects: {})
            let window = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 1000, height: 600),
                styleMask: .titled,
                backing: .buffered,
                defer: false
            )
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: view)
            window.orderFront(nil)
            defer { window.orderOut(nil) }
            let content = try #require(window.contentView)
            for _ in 0 ..< 500 where !texts(in: content).contains(#"{"total": 0}"#) {
                try await Task.sleep(for: .milliseconds(20))
            }
            #expect(texts(in: content).contains(#"{"total": 0}"#))
        }
    }
}
