/// What the inspector reads from the project and writes to it.
@MainActor
struct ProjectActions {
    var next: (TrafficRow) async -> NextTime?
    var mock: (MockRef) async -> MockDetails?
    var choose: (TrafficRow, NextAnswer) async -> Void
    var setDelay: (TrafficRow, UInt64) async -> Void
    /// Copies the response into a mock that answers the next calls.
    var mockResponse: (TrafficRow, _ name: String, _ ofServer: Bool) async -> MockRef?
    var change: (_ endpoint: String, MockDetails) async -> Void

    static let none = ProjectActions(
        next: { _ in nil },
        mock: { _ in nil },
        choose: { _, _ in },
        setDelay: { _, _ in },
        mockResponse: { _, _, _ in nil },
        change: { _, _ in }
    )
}
