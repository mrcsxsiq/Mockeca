/// What the screen of the saved endpoints reads from the project and writes to it.
@MainActor
struct EndpointActions {
    var list: () async -> [EndpointInfo]
    var mock: (MockRef) async -> MockDetails?
    var change: (_ endpoint: String, EndpointRequest) async -> Void
    var answer: (_ endpoint: String, NextAnswer) async -> Void
    var remove: (_ endpoint: String) async -> Void
    var changeMock: (_ endpoint: String, MockDetails) async -> Void
    var removeMock: (MockRef) async -> Void
    var sequence: (_ endpoint: String, [SequenceStep], _ restarts: Bool) async -> Void
    var random: (_ endpoint: String, [Share]) async -> Void
    var restart: (_ endpoint: String) async -> Void
    var content: (MockRef, NewContent) async -> Void
    /// Asks for the file a response is to send. `nil` when none is picked.
    var chooseFile: () -> NewContent?
    /// The size of a file of the project, in bytes.
    var fileSize: (_ file: String) -> Int?
    /// What was saved from the server of an endpoint, the newest first.
    var recordings: (_ endpoint: String) async -> [RecordingInfo]
    var recording: (RecordingRef) async -> RecordingDetails?
    var removeRecording: (RecordingRef) async -> Void
    /// Copies a recording into a response of the project.
    var mockRecording: (RecordingRef, _ name: String) async -> MockRef?
    var createEndpoint: (_ method: String, _ path: String, NewResponse) async -> Result<MockRef, EditProblem>
    var createResponse: (_ endpoint: String, NewResponse, _ answers: Bool) async -> Result<MockRef, EditProblem>

    static let none = EndpointActions(
        list: { [] },
        mock: { _ in nil },
        change: { _, _ in },
        answer: { _, _ in },
        remove: { _ in },
        changeMock: { _, _ in },
        removeMock: { _ in },
        sequence: { _, _, _ in },
        random: { _, _ in },
        restart: { _ in },
        content: { _, _ in },
        chooseFile: { nil },
        fileSize: { _ in nil },
        recordings: { _ in [] },
        recording: { _ in nil },
        removeRecording: { _ in },
        mockRecording: { _, _ in nil },
        createEndpoint: { _, _, _ in .failure(EditProblem(message: "")) },
        createResponse: { _, _, _ in .failure(EditProblem(message: "")) }
    )
}
