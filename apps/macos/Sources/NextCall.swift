import Foundation
import Observation

/// A mock while it is edited.
struct MockDraft: Equatable {
    let id: String
    var name: String
    var delayMs: UInt64
    var status: String
    var headers: [HeaderLine]
    var body: String
    var once: Bool
    let file: String?
    let failure: FailureKind?

    init(_ mock: MockDetails) {
        id = mock.id
        name = mock.name
        delayMs = mock.delayMs
        status = String(mock.status)
        headers = mock.headers.map { HeaderLine(name: $0.name, value: $0.value) }
        body = mock.body ?? ""
        once = mock.once
        file = mock.file
        failure = mock.failure
    }

    /// What goes to the project. A status or a header that is still being typed is left as it was.
    func details(over saved: MockDetails) -> MockDetails {
        let typed = UInt16(status).flatMap { (100 ... 599).contains($0) ? $0 : nil }
        // A name that was erased is kept.
        let called = name.trimmingCharacters(in: .whitespaces).isEmpty ? saved.name : name
        return MockDetails(
            id: id,
            name: called,
            delayMs: delayMs,
            status: typed ?? saved.status,
            headers: headers
                .filter { !$0.name.trimmingCharacters(in: .whitespaces).isEmpty }
                .map { NameValue(name: $0.name, value: $0.value) },
            body: body.isEmpty ? nil : body,
            file: file,
            failure: failure,
            once: once
        )
    }
}

/// Who answers the next call like the request of the inspector, and the mock being edited.
@MainActor @Observable
final class NextCall {
    var actions = ProjectActions.none
    private(set) var next: NextTime?
    /// The chosen mock, when a mock is chosen.
    var draft: MockDraft?
    /// What the project has of it.
    private var saved: MockDetails?
    private var row: TrafficRow?

    var answer: NextAnswer {
        next?.answer ?? .unmatched
    }

    var chosenMock: String? {
        if case let .mock(id) = answer { id } else { nil }
    }

    /// Reads it again. What is being typed stays, unless the mock changed elsewhere.
    func load(_ row: TrafficRow) async {
        if self.row?.id != row.id {
            await save()
        }
        let next = await actions.next(row)
        var mock: MockDetails?
        if let endpoint = next?.endpoint, case let .mock(id) = next?.answer {
            mock = await actions.mock(MockRef(endpoint: endpoint, mock: id))
        }
        let sameEndpoint = self.next?.endpoint == next?.endpoint
        self.row = row
        self.next = next
        if mock != saved || !sameEndpoint {
            draft = mock.map(MockDraft.init)
            saved = mock
        }
    }

    /// Writes what was edited of the mock.
    func save() async {
        guard let draft, let saved, let endpoint = next?.endpoint else { return }
        let changed = draft.details(over: saved)
        guard changed != saved else { return }
        self.saved = changed
        await actions.change(endpoint, changed)
        if self.draft?.id == draft.id, let written = await actions.mock(MockRef(endpoint: endpoint, mock: draft.id)) {
            self.saved = written
        }
    }

    func choose(_ answer: NextAnswer) async {
        guard let row, answer != self.answer else { return }
        await save()
        await actions.choose(row, answer)
        await load(row)
    }

    func setDelay(_ milliseconds: UInt64) async {
        guard let row else { return }
        await actions.setDelay(row, milliseconds)
        await load(row)
    }

    /// `false` when no mock was made.
    func mockResponse(named name: String, ofServer: Bool) async -> Bool {
        guard let row else { return false }
        await save()
        let made = await actions.mockResponse(row, name, ofServer)
        await load(row)
        return made != nil
    }
}
