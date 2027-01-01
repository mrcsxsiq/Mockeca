/// What the screen of the saved endpoints reads from the project and writes to it.
@MainActor
struct EndpointActions {
    var list: () async -> [EndpointInfo]
    var mock: (MockRef) async -> MockDetails?
    var change: (_ endpoint: String, EndpointRequest) async -> Void
    var answer: (_ endpoint: String, NextAnswer) async -> Void
    var remove: (_ endpoint: String) async -> Void
    var newMock: (_ endpoint: String, _ name: String) async -> MockRef?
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

    static let none = EndpointActions(
        list: { [] },
        mock: { _ in nil },
        change: { _, _ in },
        answer: { _, _ in },
        remove: { _ in },
        newMock: { _, _ in nil },
        changeMock: { _, _ in },
        removeMock: { _ in },
        sequence: { _, _, _ in },
        random: { _, _ in },
        restart: { _ in },
        content: { _, _ in },
        chooseFile: { nil },
        fileSize: { _ in nil }
    )
}
