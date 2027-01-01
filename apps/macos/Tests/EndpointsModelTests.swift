import AppKit
@testable import Mockeca
import SwiftUI
import Testing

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

        model.open(.response)
        model.newResponse.name = "New response"
        await model.createResponse()
        #expect(model.shown == "made")
        #expect(model.draft?.name == "New response")
        // In the fixed mode the new one answers.
        #expect(model.inUse == "made")
        #expect(model.form == nil)

        model.draft?.body = "[]"
        await model.remove(mock: "made")
        // What was typed in a response that goes is not written.
        #expect(project.written == ["respond get-orders true", "remove mock made"])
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

    @Test func theModeStartsFromTheShownResponse() async {
        let model = await loaded()

        await model.set(mode: .sequence)
        #expect(model.endpoint?.mode == .sequence(steps: [SequenceStep(answer: "empty", times: 1)], restarts: false))
        #expect(model.tag(of: "empty") == "Step 1")
        await model.set(steps: [SequenceStep(answer: "empty", times: 3)], restarts: true)
        await model.restartSequence()

        await model.set(mode: .random)
        #expect(model.tag(of: "empty") == "100%")
        await model.set(shares: [])
        #expect(model.tag(of: "empty") == nil)

        await model.set(mode: .fixed)
        #expect(project.written == [
            "sequence get-orders", "sequence get-orders", "restart get-orders",
            "random get-orders", "random get-orders", "answer get-orders",
        ])
    }

    @Test func aFileIsAskedForAndNothingChangesWithoutOne() async {
        let model = await loaded()

        await model.set(content: .file)
        #expect(project.written.isEmpty)

        project.picked = .file(source: "/tmp/receipt.pdf", contentType: "application/pdf")
        await model.set(content: .file)
        #expect(model.draft?.file == "files/receipt.pdf")
        #expect(model.about(file: "files/receipt.pdf") == "84 KB, application/json")
        #expect(model.draft.map(ContentKind.init) == .file)
        await model.set(content: .timeout)
        #expect(model.draft.map(ContentKind.init) == .timeout)
        #expect(Capture.contentType(of: URL(filePath: "/tmp/receipt.pdf")) == "application/pdf")
        #expect(Capture.contentType(of: URL(filePath: "/tmp/receipt.unknownkind")) == "application/octet-stream")
    }

    @Test func sharesOverAHundredAreNotWritten() {
        let percents = ["one": 80, "two": 30, "three": 0]
        #expect(RandomEditor.total(percents) == 110)
        #expect(RandomEditor.shares(of: ["one": 80, "three": 0], in: ["one", "two", "three"]) == [
            Share(answer: "one", percent: 80),
        ])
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

    @Test func eachModeAndContentHasItsEditor() async throws {
        let steps = RespondMode.sequence(steps: [SequenceStep(answer: "empty", times: 2)], restarts: false)
        let shares = RespondMode.random(shares: [
            Share(answer: "empty", percent: 40),
            Share(answer: "real", percent: 5),
        ])
        var file = FakeEndpoints.details("empty", "Empty list", body: "")
        file.body = nil
        file.file = "files/receipt.pdf"
        var dropped = file
        dropped.failure = .noConnection
        var silent = file
        silent.failure = .timeout

        for (mode, mock) in [(steps, file), (shares, dropped), (.fixed, silent)] {
            project.endpoints[0].mode = mode
            project.mocks["empty"] = mock
            let model = await loaded()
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
            try await Task.sleep(for: .milliseconds(300))
            #expect(model.draft != nil)
        }
        // Drawing the screen writes nothing.
        #expect(project.written.isEmpty)
    }
}
