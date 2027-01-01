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
    var changeResponse: (ResponseChanges) -> Void
    var answer: (HeldAnswer) -> Void
    /// Picks the response of the next try of a request the app gave up on.
    var answerNext: (HeldAnswer) -> Void
    var abort: () -> Void
    var saveMock: (_ name: String, _ status: UInt16, _ headers: [NameValue], _ body: String) async -> Void
    var removeBreakpoint: () -> Void
    /// Lets every other request that waits go on as it is.
    var resumeOthers: () -> Void
    /// Closes the popup of a request the app gave up on.
    var dismiss: () -> Void
}

/// The popup of a request stopped at a breakpoint, before the server or with its answer.
@MainActor @Observable
final class PopupModel {
    let held: HeldRequest
    private let actions: PopupActions
    private let stopsAtResponse: Bool

    /// Nil until it is read.
    var request: RequestDraft?
    /// The held answer, on the response side. Nil until it is read.
    var answer: AnswerDraft?
    /// The response being edited to take the place of the server's, when one is.
    var response: ResponseDraft?
    var removeBreakpoint = false
    var saveAsMock = false
    private(set) var gaveUp = false
    private(set) var ready = ReadyAnswer.all(nil)
    private(set) var next: NextTime?

    init(held: HeldRequest, actions: PopupActions, stopsAtResponse: Bool) {
        self.held = held
        self.actions = actions
        self.stopsAtResponse = stopsAtResponse
    }

    func load() async {
        defer {
            if held.gaveUp {
                appGaveUp()
            }
        }
        guard request == nil, answer == nil else { return }
        if let details = await actions.details(held.id) {
            if held.atResponse {
                answer = details.held.map(AnswerDraft.init)
            } else {
                request = RequestDraft(held: held, details: details, stopAtResponse: stopsAtResponse)
            }
        }
        next = await actions.next(held.id)
        ready = ReadyAnswer.all(next)
    }

    /// Whether what goes on is not what came.
    var edited: Bool {
        held.atResponse ? answer?.changes != nil : request?.edited == true
    }

    /// Whether the main button can be used: a status that is being typed is not one.
    var canSend: Bool {
        if let response {
            return response.code != nil
        }
        return answer.map { $0.code != nil } ?? true
    }

    /// Who answers when the request goes on, or who did, once the answer is held.
    var answerer: (name: String, mocked: Bool) {
        let server = (String(localized: "Server"), false)
        if held.atResponse {
            return answer?.mockedBy.map { ($0, true) } ?? server
        }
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
        decide(answer.answer)
    }

    /// The app is not waiting anymore. What was typed of the answer it will not get stays, to
    /// be given to its next try.
    func appGaveUp() {
        guard !gaveUp else { return }
        gaveUp = true
        guard response == nil, let answer, let code = answer.code, answer.changes != nil else { return }
        let typed = MockDetails(
            id: "",
            name: "",
            delayMs: 0,
            status: code,
            headers: RequestDraft.values(answer.headers),
            body: answer.body,
            file: nil,
            failure: false,
            once: false
        )
        response = ResponseDraft(source: .typed, name: nil, response: typed)
    }

    /// To this request, or to its next try when the app gave up on this one.
    private func decide(_ answer: HeldAnswer) {
        finish {
            if gaveUp {
                actions.answerNext(answer)
                actions.dismiss()
            } else {
                actions.answer(answer)
            }
        }
    }

    /// The main button: what is on screen goes on.
    func send() async {
        guard let response else {
            if gaveUp {
                finish { actions.dismiss() }
            } else {
                goOn()
            }
            return
        }
        guard let answer = response.answer, let code = response.code else { return }
        decide(answer)
        if saveAsMock {
            let headers = RequestDraft.values(response.headers)
            await actions.saveMock(response.savedName(), code, headers, response.body)
        }
    }

    /// Lets this one go on with what is on screen, and the others as they are.
    func continueAll() {
        guard canSend else { return }
        goOn()
        actions.resumeOthers()
    }

    func abort() {
        finish { actions.abort() }
    }

    /// Lets the held request, or the held answer, go on.
    private func goOn() {
        guard canSend else { return }
        let changes = request?.changes
        let edits = answer?.changes
        finish {
            if let changes {
                actions.change(changes)
            } else if let edits {
                actions.changeResponse(edits)
            } else {
                actions.resume()
            }
        }
    }

    private func finish(_ decide: () -> Void) {
        if removeBreakpoint {
            actions.removeBreakpoint()
        }
        decide()
    }
}
