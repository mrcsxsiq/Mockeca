import AppKit
@testable import Mockeca
import SwiftUI
import Testing

@MainActor
struct SavedResponsesTests {
    private let project = FakeEndpoints()

    private func loaded() async -> EndpointsModel {
        let model = EndpointsModel()
        model.actions = project.actions
        await model.load()
        return model
    }

    private func record() {
        project.recorded["get-orders"] = [
            RecordingInfo(id: "2", status: 200, recordedAtMs: 1_798_830_720_000),
            RecordingInfo(id: "1", status: 503, recordedAtMs: 1),
        ]
    }

    @Test func whatWasRecordedIsShownUsedAndForgotten() async {
        record()
        let model = await loaded()

        await model.show(recording: "2")
        #expect(model.recording == "2")
        #expect(model.shown == nil)
        #expect(model.draft == nil)
        #expect(model.recorded?.body == #"{"total": 1}"#)

        await model.useRecording()
        #expect(model.inUse == "copy-2")
        #expect(model.shown == "copy-2")
        #expect(model.recording == nil)

        // Editing it makes a response, and leaves what answers.
        await model.show(recording: "1")
        await model.editRecording()
        #expect(model.shown == "copy-1")
        #expect(model.inUse == "copy-2")

        await model.show(recording: "1")
        await model.remove(recording: "1")
        #expect(model.recording == nil)
        #expect(model.recordings.map(\.id) == ["2"])
        #expect(project.written == ["mock 2", "answer get-orders", "mock 1", "forget 1"])
    }

    @Test func aStepOrAShareThatNamesARecordingUsesAResponseMadeOfIt() async {
        record()
        let model = await loaded()
        #expect(model.recordingChoices.map(\.id) == ["recording:2", "recording:1"])
        #expect(model.recordingChoices[1].name.hasPrefix("503, "))

        await model.set(mode: .sequence)
        await model.set(steps: [SequenceStep(answer: "recording:2", times: 1)], restarts: false)
        let steps = [SequenceStep(answer: "copy-2", times: 1)]
        #expect(model.endpoint?.mode == .sequence(steps: steps, restarts: false))

        await model.set(mode: .random)
        await model.set(shares: [Share(answer: "recording:2", percent: 30), Share(answer: "copy-2", percent: 20)])
        #expect(model.endpoint?.mode == .random(shares: [Share(answer: "copy-2", percent: 50)]))
    }

    @Test func aNewEndpointIsOpenedAndARefusedOneKeepsWhatWasTyped() async {
        let model = await loaded()
        model.open(.endpoint)
        model.newEndpoint.path = "/v1/stores/:id"
        // With no name there is nothing to send yet.
        await model.createEndpoint()
        #expect(project.written.isEmpty)

        model.newEndpoint.name = "With reviews"
        project.refusal = "there is already an endpoint"
        await model.createEndpoint()
        #expect(model.form == .endpoint)
        #expect(model.formProblem == "there is already an endpoint")
        #expect(model.newEndpoint.name == "With reviews")

        project.refusal = nil
        await model.createEndpoint()
        #expect(model.form == nil)
        #expect(model.selected == "new-endpoint")
        #expect(model.shown == "made")
        #expect(model.newEndpoint.name.isEmpty)
        #expect(model.newEndpoint.path == "/")
    }

    @Test func aNewResponseAnswersOnlyInTheFixedMode() async {
        let model = await loaded()
        await model.set(mode: .sequence)

        model.open(.response)
        model.newResponse.name = "Slow"
        model.newResponse.kind = .file
        project.picked = nil
        model.chooseFile(for: .response)
        #expect(model.newResponse.response == nil)
        project.picked = .file(source: "/tmp/receipt.pdf", contentType: "application/pdf")
        model.chooseFile(for: .response)
        model.chooseFile(for: .endpoint)
        #expect(model.newEndpoint.file == project.picked)
        await model.createResponse()

        #expect(project.written.last == "respond get-orders false")
        #expect(model.shown == "made")
        model.open(.response)
        model.newResponse.name = "Left"
        model.cancelForm()
        #expect(model.form == nil)
        #expect(model.newResponse.name.isEmpty)
    }

    @Test func aFormSaysWhenSomethingIsMissing() {
        var form = ResponseForm()
        #expect(form.response == nil)
        form.name = " Gone "
        #expect(form.response?.name == "Gone")
        form.status = 99
        #expect(form.response == nil)
        // A failure has no status.
        form.kind = .timeout
        #expect(form.response?.content == .timeout)
        form.kind = .noConnection
        #expect(form.response?.content == .noConnection)
        #expect(form.pathIsValid)
        form.path = "orders"
        #expect(!form.pathIsValid)

        #expect(NewEndpointView.matched([NameValue(name: "id", value: "3")]) == "Matches, id = 3")
        #expect(EndpointsModel.name(recordedAtMs: 1).hasPrefix("Recorded "))
    }

    @Test func theSheetsAndTheRecordingAreDrawn() async throws {
        record()
        let model = await loaded()
        model.newEndpoint.path = "/v1/stores/:id"
        model.newEndpoint.test = "/v1/stores/3"
        model.newEndpoint.name = "With reviews"
        model.formProblem = "there is already an endpoint"
        try await draw(NewEndpointView(model: model))
        model.newEndpoint.test = "/v1/shops/3"
        model.newEndpoint.kind = .file
        try await draw(NewEndpointView(model: model))
        for kind in ContentKind.allCases {
            model.newResponse.kind = kind
            model.newResponse.file = kind == .file ? .file(source: "/tmp/a.pdf", contentType: "application/pdf") : nil
            try await draw(NewResponseView(model: model))
        }

        await model.show(recording: "2")
        try await draw(EndpointsView(model: model, hasProject: true, reload: "", openProjects: {}))
        #expect(model.recording == "2")
        // Drawing writes nothing.
        #expect(project.written.isEmpty)
    }

    private func draw(_ view: some View) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1000, height: 660),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view)
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(200))
    }

    @Test func withNoEngineNothingIsWritten() async throws {
        let capture = Capture()
        let actions = capture.endpointActions
        let recording = RecordingRef(endpoint: "get-orders", recording: "1")

        #expect(await actions.recordings("get-orders").isEmpty)
        #expect(await actions.recording(recording) == nil)
        #expect(await actions.mockRecording(recording, "Copy") == nil)
        await actions.removeRecording(recording)
        var form = ResponseForm()
        form.name = "Empty"
        let response = try #require(form.response)
        let refused = Result<MockRef, EditProblem>.failure(EditProblem(message: "The proxy is not running."))
        #expect(await actions.createEndpoint("GET", "/a", response) == refused)
        #expect(await actions.createResponse("get-orders", response, true) == refused)
        capture.saveAll(in: [.done(id: 1, durationMs: 1, size: 0, contentType: nil)])
        #expect(capture.problem == nil)
    }
}
