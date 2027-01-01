import Foundation

/// What is typed in the sheets that add an endpoint or a response. It stays when the sheet gives
/// way to a held request.
struct ResponseForm: Equatable {
    var method = "GET"
    var path = "/"
    /// A path to try the pattern with.
    var test = ""
    var name = ""
    var status = 200
    var delayMs: UInt64 = 0
    var kind = ContentKind.json
    var headers = [HeaderLine(name: "content-type", value: "application/json")]
    var body = "{\n  \n}"
    /// The picked file, when the response sends one.
    var file: NewContent?

    static let methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"]
    static let statuses = [200, 204, 400, 401, 404, 429, 500, 503]

    private var content: NewContent? {
        switch kind {
        case .json: .json
        case .file: file
        case .noConnection: .noConnection
        case .timeout: .timeout
        }
    }

    /// Nil while something is missing.
    var response: NewResponse? {
        let named = name.trimmingCharacters(in: .whitespaces)
        let failure = kind == .noConnection || kind == .timeout
        guard !named.isEmpty, failure || (100 ... 599).contains(status), let content else { return nil }
        return NewResponse(
            name: named,
            status: UInt16(exactly: status) ?? 200,
            delayMs: delayMs,
            headers: headers.map { NameValue(name: $0.name, value: $0.value) },
            body: body,
            content: content
        )
    }

    var pathIsValid: Bool {
        path.hasPrefix("/")
    }
}

/// The sheets of the saved endpoints (screens 18 and 19).
enum FormKind: Identifiable {
    case endpoint, response

    var id: Self {
        self
    }
}

/// Why something could not be written.
struct EditProblem: Error, Equatable {
    let message: String
}
