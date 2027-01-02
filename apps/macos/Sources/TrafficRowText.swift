import Foundation

/// What the columns say about a row, and how rows are filtered and sorted by it.
extension TrafficRow {
    private static let thisMac = String(localized: "This Mac")
    private static let server = String(localized: "Server")
    private static let yourJSON = String(localized: "Your JSON")
    private static let noMock = String(localized: "No mock")
    private static let empty = String(localized: "Empty")

    /// Nil for a host that is not read, which is not a request.
    var deviceText: String? {
        via == nil ? nil : device ?? Self.thisMac
    }

    var timeText: String {
        time.formatted(.dateTime.hour(.twoDigits(amPM: .omitted)).minute().second())
    }

    var statusText: String {
        switch outcome {
        case .waiting, .stalled: String(localized: "Waiting")
        case .held: String(localized: "Held")
        case .gaveUp: String(localized: "Gave up")
        case .dropped: String(localized: "Dropped")
        case .failed: String(localized: "Failed")
        case let .answered(status), let .mocked(status, _): String(status)
        case .notRead, .refused, .readFromNowOn: ""
        }
    }

    /// The status the app got, when it got one.
    var status: Int? {
        switch outcome {
        case let .answered(status), let .mocked(status, _): status
        default: nil
        }
    }

    var durationText: String {
        if case .held = outcome {
            return "…"
        }
        return duration.map { Self.durationText(milliseconds: $0) } ?? ""
    }

    static func durationText(milliseconds: UInt64) -> String {
        if milliseconds < 1000 {
            return String(localized: "\(Int(milliseconds)) ms")
        }
        return String(localized: "\(oneDecimal(Double(milliseconds) / 1000)) s")
    }

    var sizeText: String {
        guard let size, size > 0 else { return "" }
        return Self.sizeText(bytes: size)
    }

    static func sizeText(bytes: UInt64) -> String {
        if bytes < 1000 {
            return String(localized: "\(Int(bytes)) B")
        }
        if bytes < 1_000_000 {
            return String(localized: "\(oneDecimal(Double(bytes) / 1000)) KB")
        }
        return String(localized: "\(oneDecimal(Double(bytes) / 1_000_000)) MB")
    }

    /// The kind of the body, from its content type.
    var typeText: String {
        guard let size else { return "" }
        if size == 0 {
            return Self.empty
        }
        guard let contentType else { return "" }
        let mime = contentType.prefix { $0 != ";" }.trimmingCharacters(in: .whitespaces).lowercased()
        if mime.hasSuffix("json") {
            return "JSON"
        }
        if mime.hasSuffix("xml") {
            return "XML"
        }
        let subtype = mime.split(separator: "/").last.map(String.init) ?? mime
        return (subtype.hasPrefix("x-") ? String(subtype.dropFirst(2)) : subtype).uppercased()
    }

    /// Who simulated the answer, when it was not the server.
    var author: AnsweredBy? {
        switch outcome {
        case let .mocked(_, author), let .dropped(author), let .stalled(author): author
        default: nil
        }
    }

    var answeredByText: String {
        if case .answered = outcome {
            return Self.server
        }
        return switch author {
        case .popup: Self.yourJSON
        case let .mock(name), let .rule(name), let .scenario(name): name
        case .noMock: Self.noMock
        case let .network(profile): profile.title
        case nil: ""
        }
    }

    func matches(_ text: String) -> Bool {
        let all = "\(method) \(host)\(path) \(statusText) \(answeredByText)"
        return all.range(of: text, options: .caseInsensitive) != nil
    }

    private static func oneDecimal(_ value: Double) -> String {
        value.formatted(.number.precision(.fractionLength(1)).grouping(.never))
    }
}

/// What a row is sorted by in one column. Rows with nothing there stay last either way.
private enum SortKey: Equatable {
    case number(Double)
    case text(String)
    case missing

    init(_ row: TrafficRow, column: TrafficColumn) {
        switch column {
        case .time: self = .number(row.time.timeIntervalSinceReferenceDate)
        case .status: self = row.status.map { .number(Double($0)) } ?? SortKey(text: row.statusText)
        case .duration: self = row.duration.map { .number(Double($0)) } ?? .missing
        case .size: self = row.size.map { .number(Double($0)) } ?? .missing
        default: self = SortKey(text: SortKey.words(row, column: column))
        }
    }

    private init(text: String) {
        self = text.isEmpty ? .missing : .text(text)
    }

    private static func words(_ row: TrafficRow, column: TrafficColumn) -> String {
        switch column {
        case .device: row.deviceText ?? ""
        case .method: row.method
        case .path: row.path
        case .answeredBy: row.answeredByText
        case .host: row.host
        default: row.typeText
        }
    }

    /// Numbers come before words, as statuses do before "Waiting".
    func comesBefore(_ other: SortKey) -> Bool {
        switch (self, other) {
        case let (.number(mine), .number(theirs)): mine < theirs
        case let (.text(mine), .text(theirs)): mine < theirs
        case (.number, .text): true
        default: false
        }
    }
}

extension [TrafficRow] {
    /// The rows to show, out of rows that are oldest first. With no sort the newest comes first.
    func shown(matching text: String, device: String?, sort: TrafficSort?) -> [TrafficRow] {
        var shown: [TrafficRow] = reversed()
        if let device {
            shown = shown.filter { $0.deviceText == device }
        }
        let text = text.trimmingCharacters(in: .whitespaces)
        if !text.isEmpty {
            shown = shown.filter { $0.matches(text) }
        }
        guard let sort else { return shown }
        // Each key is worked out once; rows that tie stay newest first.
        let keyed = shown.map { (key: SortKey($0, column: sort.column), row: $0) }
        return keyed.sorted { left, right in
            if left.key == right.key {
                return left.row.id > right.row.id
            }
            if left.key == .missing || right.key == .missing {
                return right.key == .missing
            }
            return sort.ascending ? left.key.comesBefore(right.key) : right.key.comesBefore(left.key)
        }.map(\.row)
    }
}
