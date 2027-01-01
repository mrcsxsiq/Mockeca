import Foundation

/// A held request while it is edited. Only what changed goes back to the engine, so that what
/// was not touched is sent byte for byte.
struct RequestDraft: Equatable {
    var method: String
    /// The path and the query.
    var target: String
    var headers: [HeaderLine]
    var body: String
    var stopAtResponse: Bool
    /// Why the body cannot be edited, when it cannot.
    let fixedBody: BodyText?

    private let original: RequestChanges

    init(held: HeldRequest, details: ExchangeDetails, stopAtResponse: Bool) {
        method = held.method
        target = held.path
        headers = details.request.headers.map { HeaderLine(name: $0.name, value: $0.value) }
        self.stopAtResponse = stopAtResponse
        switch details.request.body {
        case let .text(text):
            body = text
            fixedBody = nil
        case .empty:
            body = ""
            fixedBody = nil
        case .binary, .notKept:
            body = ""
            fixedBody = details.request.body
        }
        original = RequestChanges(
            method: held.method,
            target: held.path,
            headers: details.request.headers,
            body: body,
            stopResponse: stopAtResponse
        )
    }

    /// Whether what goes to the server is not what the app sent.
    var edited: Bool {
        guard let changes else { return false }
        return changes.method != nil || changes.target != nil || changes.headers != nil || changes.body != nil
    }

    /// Nil when nothing was changed.
    var changes: RequestChanges? {
        let headers = Self.values(headers)
        let changes = RequestChanges(
            method: method == original.method ? nil : method,
            target: target == original.target ? nil : target,
            headers: headers == original.headers ? nil : headers,
            body: body == original.body ? nil : body,
            stopResponse: stopAtResponse == original.stopResponse ? nil : stopAtResponse
        )
        let none = RequestChanges(method: nil, target: nil, headers: nil, body: nil, stopResponse: nil)
        return changes == none ? nil : changes
    }

    static func values(_ lines: [HeaderLine]) -> [NameValue] {
        lines
            .filter { !$0.name.trimmingCharacters(in: .whitespaces).isEmpty }
            .map { NameValue(name: $0.name, value: $0.value) }
    }
}

/// A held answer while it is edited. Only what changed goes back to the engine, so that what
/// was not touched is delivered byte for byte.
struct AnswerDraft: Equatable {
    var status: String
    var headers: [HeaderLine]
    var body: String
    /// Why the body cannot be edited, when it cannot.
    let fixedBody: BodyText?
    /// What marks the answer as simulated, when it is.
    let mockedBy: String?

    private let original: ResponseChanges

    init(_ held: AnswerDetails) {
        status = String(held.status)
        let message = held.message
        headers = message.headers.map { HeaderLine(name: $0.name, value: $0.value) }
        mockedBy = message.headers
            .first { $0.name.lowercased() == "x-mockeca" }
            .map { $0.value.removingPercentEncoding ?? $0.value }
        switch message.body {
        case let .text(text):
            body = text
            fixedBody = nil
        case .empty:
            body = ""
            fixedBody = nil
        case .binary, .notKept:
            body = ""
            fixedBody = message.body
        }
        original = ResponseChanges(status: held.status, headers: message.headers, body: body)
    }

    var code: UInt16? {
        UInt16(status).flatMap { (100 ... 599).contains($0) ? $0 : nil }
    }

    /// Nil when nothing was changed. A status still being typed changes nothing.
    var changes: ResponseChanges? {
        let headers = RequestDraft.values(headers)
        let changes = ResponseChanges(
            status: code == original.status ? nil : code,
            headers: headers == original.headers ? nil : headers,
            body: body == original.body ? nil : body
        )
        return changes == ResponseChanges(status: nil, headers: nil, body: nil) ? nil : changes
    }
}

/// A response while it is edited at the popup, to be returned this one time.
struct ResponseDraft: Equatable {
    enum Source: Equatable {
        /// A mock of the project, which stays as it is.
        case saved(MockRef, MockDetails)
        case ready
        case typed
    }

    let source: Source
    /// The response it started from; nil for one typed from scratch.
    let name: String?
    var status: String
    var headers: [HeaderLine]
    var body: String

    init(source: Source, name: String?, response: MockDetails) {
        self.source = source
        self.name = name
        status = String(response.status)
        headers = response.headers.map { HeaderLine(name: $0.name, value: $0.value) }
        body = response.body ?? ""
    }

    static var typed: ResponseDraft {
        let json = NameValue(name: "Content-Type", value: "application/json; charset=utf-8")
        let response = MockDetails(
            id: "",
            name: "",
            delayMs: 0,
            status: 200,
            headers: [json],
            body: "{\n  \n}",
            file: nil,
            failure: false,
            once: false
        )
        return ResponseDraft(source: .typed, name: nil, response: response)
    }

    /// The file of the project it sends, which is not edited here.
    var file: String? {
        if case let .saved(_, mock) = source { mock.file } else { nil }
    }

    var code: UInt16? {
        UInt16(status).flatMap { (100 ... 599).contains($0) ? $0 : nil }
    }

    /// Nil while the status is not one.
    var answer: HeldAnswer? {
        guard let code else { return nil }
        let headers = RequestDraft.values(headers)
        guard case let .saved(mock, saved) = source else {
            return .typed(status: code, headers: headers, body: body)
        }
        var edited = saved
        edited.status = code
        edited.headers = headers
        edited.body = body.isEmpty ? nil : body
        return .mock(mock: mock, edited: edited)
    }

    /// The name of the mock, when it is kept.
    func savedName(now: Date = .now) -> String {
        guard let name else {
            return String(localized: "Typed at \(now.formatted(date: .omitted, time: .shortened))")
        }
        return String(localized: "\(name) (edited)")
    }
}

/// A response that can be returned with one click.
struct ReadyAnswer: Identifiable, Equatable {
    enum Kind: Hashable {
        case mock(MockRef)
        case serverError
        case noConnection
    }

    let kind: Kind
    let name: String
    /// Nil for one that gives the app no response at all.
    let status: UInt16?

    var id: Kind {
        kind
    }

    var editable: Bool {
        status != nil
    }

    var answer: HeldAnswer {
        switch kind {
        case let .mock(mock): .mock(mock: mock, edited: nil)
        case .serverError: .serverError
        case .noConnection: .noConnection
        }
    }

    /// The mocks of the endpoint, and the two that any request has.
    static func all(_ next: NextTime?) -> [ReadyAnswer] {
        let mocks = next?.mocks ?? []
        var answers = mocks.compactMap { mock in
            next?.endpoint.map { endpoint in
                ReadyAnswer(
                    kind: .mock(MockRef(endpoint: endpoint, mock: mock.id)),
                    name: mock.name,
                    status: mock.status
                )
            }
        }
        if !mocks.contains(where: { $0.name == "Server error" }) {
            answers.append(ReadyAnswer(kind: .serverError, name: String(localized: "Server error"), status: 500))
        }
        if !mocks.contains(where: { $0.status == nil }) {
            answers.append(ReadyAnswer(kind: .noConnection, name: String(localized: "No connection"), status: nil))
        }
        return answers
    }
}
