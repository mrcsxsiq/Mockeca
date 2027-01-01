import Foundation

/// The responses saved from the server, and the sheets that add endpoints and responses.
extension EndpointsModel {
    /// What a sequence or a random answer says of a recording, until it is made a response.
    static let recordingPrefix = "recording:"

    /// When it was recorded, such as "Today at 15:12".
    static func when(_ recordedAtMs: UInt64) -> String {
        let formatter = DateFormatter()
        formatter.doesRelativeDateFormatting = true
        formatter.dateStyle = .medium
        formatter.timeStyle = .short
        return formatter.string(from: date(recordedAtMs))
    }

    /// The name of a response made of a recording. The day is written: "today" would not be true
    /// for long.
    static func name(recordedAtMs: UInt64) -> String {
        let when = date(recordedAtMs).formatted(date: .abbreviated, time: .shortened)
        return String(localized: "Recorded \(when)")
    }

    private static func date(_ recordedAtMs: UInt64) -> Date {
        Date(timeIntervalSince1970: Double(recordedAtMs) / 1000)
    }

    /// The recordings, as the editors of the modes list them.
    var recordingChoices: [MockChoice] {
        recordings.map { recording in
            MockChoice(
                id: Self.recordingPrefix + recording.id,
                name: "\(recording.status), \(Self.when(recording.recordedAtMs))",
                status: recording.status
            )
        }
    }

    /// The id of the response that `answer` stands for, which is made when it names a recording.
    func response(for answer: String) async -> String {
        guard answer.hasPrefix(Self.recordingPrefix) else { return answer }
        let id = String(answer.dropFirst(Self.recordingPrefix.count))
        return await mock(of: id)?.mock ?? answer
    }

    private func mock(of id: String) async -> MockRef? {
        guard let selected, let info = recordings.first(where: { $0.id == id }) else { return nil }
        let recording = RecordingRef(endpoint: selected, recording: id)
        return await actions.mockRecording(recording, Self.name(recordedAtMs: info.recordedAtMs))
    }

    /// Opens the shown recording as a response of the project, to edit.
    func editRecording() async {
        guard let recording, let made = await mock(of: recording) else { return }
        await show(mock: made.mock)
        await load()
    }

    /// Makes what was recorded the answer of the next calls.
    func useRecording() async {
        guard let recording, let made = await mock(of: recording) else { return }
        await actions.answer(made.endpoint, .mock(id: made.mock))
        await show(mock: made.mock)
        await load()
    }

    func remove(recording id: String) async {
        guard let selected else { return }
        await actions.removeRecording(RecordingRef(endpoint: selected, recording: id))
        await load()
    }

    func open(_ kind: FormKind) {
        formProblem = nil
        form = kind
    }

    /// The sheet is put away, and what was typed in it is forgotten.
    func cancelForm() {
        switch form {
        case .endpoint: newEndpoint = ResponseForm()
        case .response: newResponse = ResponseForm()
        case nil: break
        }
        form = nil
    }

    func createEndpoint() async {
        guard newEndpoint.pathIsValid, let response = newEndpoint.response else { return }
        await save()
        switch await actions.createEndpoint(newEndpoint.method, newEndpoint.path, response) {
        case let .success(made):
            cancelForm()
            reveal = made
            await load()
        case let .failure(problem):
            formProblem = problem.message
        }
    }

    /// In the fixed mode the new response answers; the other modes are set up by hand.
    func createResponse() async {
        guard let endpoint, let response = newResponse.response else { return }
        await save()
        switch await actions.createResponse(endpoint.id, response, endpoint.mode == .fixed) {
        case let .success(made):
            cancelForm()
            reveal = made
            await load()
        case let .failure(problem):
            formProblem = problem.message
        }
    }

    /// Picks the file of the response being added.
    func chooseFile(for kind: FormKind) {
        guard let file = actions.chooseFile() else { return }
        switch kind {
        case .endpoint: newEndpoint.file = file
        case .response: newResponse.file = file
        }
    }
}
