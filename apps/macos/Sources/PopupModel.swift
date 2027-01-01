import Foundation
import Observation

/// What the popup of a held request reads and does.
struct PopupActions {
    var details: (UInt64) async -> ExchangeDetails?
    var next: (UInt64) async -> NextTime?
    var mock: (MockRef) async -> MockDetails?
    var serverError: () -> MockDetails
    var resume: () -> Void
    var change: (RequestChanges) -> Void
    var answer: (HeldAnswer) -> Void
    var abort: () -> Void
    var saveMock: (_ name: String, _ status: UInt16, _ headers: [NameValue], _ body: String) async -> Void
    var removeBreakpoint: () -> Void
    /// Closes the popup of a request the app gave up on.
    var dismiss: () -> Void
}

/// The popup of a request stopped before it goes to the server.
@MainActor @Observable
final class PopupModel {
    let held: HeldRequest
    private let actions: PopupActions
    private let stopsAtResponse: Bool

    /// Nil until it is read.
    var request: RequestDraft?
    /// The response being edited, when one is.
    var response: ResponseDraft?
    var removeBreakpoint = false
    var saveAsMock = false
    private(set) var ready = ReadyAnswer.all(nil)
    private(set) var next: NextTime?

    init(held: HeldRequest, actions: PopupActions, stopsAtResponse: Bool) {
        self.held = held
        self.actions = actions
        self.stopsAtResponse = stopsAtResponse
    }

    func load() async {
        guard request == nil else { return }
        if let details = await actions.details(held.id) {
            request = RequestDraft(held: held, details: details, stopAtResponse: stopsAtResponse)
        }
        next = await actions.next(held.id)
        ready = ReadyAnswer.all(next)
    }

    /// Who answers when the request goes on.
    var answerer: (name: String, mocked: Bool) {
        let server = (String(localized: "Server"), false)
        guard let next else { return server }
        switch next.answer {
        case let .mock(id):
            return next.mocks.first { $0.id == id }.map { ($0.name, true) } ?? server
        case .serverError:
            return (String(localized: "Server error"), true)
        case .noConnection:
            return (String(localized: "No connection"), true)
        case .sequence:
            return (String(localized: "Sequence"), true)
        case .random:
            return (String(localized: "Random"), true)
        case .unmatched:
            switch next.unmatched {
            case .error: return (String(localized: "No mock: error"), true)
            case .drop: return (String(localized: "No connection"), true)
            case .pass, .breakpoint: return server
            }
        case .real, .breakpoint:
            return server
        }
    }

    /// Edits a response before it is returned.
    func edit(_ answer: ReadyAnswer) async {
        switch answer.kind {
        case let .mock(mock):
            guard let saved = await actions.mock(mock) else { return }
            response = ResponseDraft(source: .saved(mock, saved), name: answer.name, response: saved)
        case .serverError:
            response = ResponseDraft(source: .ready, name: answer.name, response: actions.serverError())
        case .noConnection:
            break
        }
    }

    func typeJSON() {
        response = .typed
    }

    func back() {
        response = nil
        saveAsMock = false
    }

    func use(_ answer: ReadyAnswer) {
        finish { actions.answer(answer.answer) }
    }

    /// The main button: what is on screen goes on.
    func send() async {
        guard let response else {
            let changes = request?.changes
            finish {
                if let changes {
                    actions.change(changes)
                } else {
                    actions.resume()
                }
            }
            return
        }
        guard let answer = response.answer, let code = response.code else { return }
        finish { actions.answer(answer) }
        if saveAsMock {
            let headers = RequestDraft.values(response.headers)
            await actions.saveMock(response.savedName(), code, headers, response.body)
        }
    }

    func abort() {
        finish { actions.abort() }
    }

    private func finish(_ decide: () -> Void) {
        if removeBreakpoint {
            actions.removeBreakpoint()
        }
        decide()
    }
}
