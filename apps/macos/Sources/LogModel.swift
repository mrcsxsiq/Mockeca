import Foundation
import Observation

/// One line of the log: a request, or something the proxy did on its own.
struct LogEntry: Identifiable, Equatable {
    enum Level: CaseIterable {
        case info, warning, error
    }

    enum End: Equatable {
        case open, held, answered, dropped, stalled, gaveUp
        case failed(String)
    }

    /// A step of a request, with the time since it arrived.
    struct Line: Identifiable, Equatable {
        let id: Int
        let after: UInt64
        let step: LogStep
    }

    struct Request: Equatable {
        let id: UInt64
        let method: String
        let host: String
        /// Without the query, which can hold secrets.
        let path: String
        var lines: [Line] = []
        var end = End.open
        var status: Int?
        var author: AnsweredBy?
        var duration: UInt64?
    }

    enum Kind: Equatable {
        case request(Request)
        case listening(port: UInt16)
        case connected(names: [String])
        case asks(name: String, address: String)
        case joined(name: String, address: String)
        case refused(host: String, trusted: Bool)
        case notRead(host: String)
        case blocked(host: String)
        case project(reason: String)
    }

    /// What can be done about a line.
    enum Fix: Equatable {
        case passThrough(String)
        case read(String)
    }

    let id: Int
    let time: Date
    var kind: Kind
    var device: String?
    var fixed = false

    var level: Level {
        switch kind {
        case .refused: .error
        case .project: .warning
        case let .request(request):
            switch request.end {
            case .failed: .error
            case .gaveUp: .warning
            default: request.author == .noMock ? .warning : .info
            }
        default: .info
        }
    }

    var fix: Fix? {
        switch kind {
        case let .refused(host, _): .passThrough(host)
        case let .notRead(host): .read(host)
        default: nil
        }
    }

    var request: Request? {
        if case let .request(request) = kind {
            request
        } else {
            nil
        }
    }
}

/// What the screen asks of the rest of the app.
@MainActor
struct LogActions {
    var curl: (UInt64) async -> String?
    var passThrough: (String) -> Void
    var read: (String) -> Void

    static let none = LogActions(curl: { _ in nil }, passThrough: { _ in }, read: { _ in })
}

/// What the proxy did and why, kept in memory only.
@MainActor @Observable
final class LogModel {
    static let limit = TrafficModel.limit

    private(set) var entries: [LogEntry] = []
    /// How many of them are errors, for the sidebar.
    private(set) var errors = 0
    var actions = LogActions.none
    /// The name of the device that sent a request.
    var device: (UInt64) -> String? = { _ in nil }
    var selected: LogEntry.ID?
    /// The level shown; all of them without one.
    var level: LogEntry.Level?
    var search = ""

    private var nextID = 0
    private var lineID = 0
    /// The entry of each request that can still change.
    private var requests: [UInt64: Int] = [:]
    /// The entry of a host or of a device, which is said once.
    private var said: [String: Int] = [:]

    var current: LogEntry? {
        selected.flatMap { place(of: $0) }.map { entries[$0] }
    }

    var shown: [LogEntry] {
        let words = search.trimmingCharacters(in: .whitespaces)
        guard level != nil || !words.isEmpty else { return entries }
        return entries.filter { entry in
            (level == nil || entry.level == level)
                && (words.isEmpty || entry.line.localizedCaseInsensitiveContains(words))
        }
    }

    func count(_ level: LogEntry.Level) -> Int {
        entries.count { $0.level == level }
    }

    func apply(_ events: [TrafficEvent], now: Date = .now) {
        for event in events {
            switch event {
            case let .request(id, method, _, host, _, target, _, _, time):
                let path = String(target.prefix { $0 != "?" })
                let request = LogEntry.Request(id: id, method: method, host: host, path: path)
                requests[id] = append(.request(request), at: time, device: device(id))
            case let .step(id, after, step):
                lineID += 1
                change(id) { $0.lines.append(LogEntry.Line(id: lineID, after: after, step: step)) }
            case .response, .answered, .dropped, .stalled, .held, .gaveUp, .failed, .done:
                settle(event)
            case .passedThrough, .refused, .blocked, .deviceAsks, .deviceJoined, .projectProblem:
                note(event, now: now)
            // The live messages have their own screen.
            case .projectChanged, .opened, .message, .released, .discarded, .closed:
                break
            }
        }
        trim()
    }

    func listening(on port: UInt16, now: Date = .now) {
        _ = append(.listening(port: port), at: now)
    }

    func connected(_ names: [String], now: Date = .now) {
        guard !names.isEmpty else { return }
        _ = append(.connected(names: names), at: now)
    }

    func fix() {
        guard let selected, let index = place(of: selected), !entries[index].fixed else { return }
        switch entries[index].fix {
        case let .passThrough(host): actions.passThrough(host)
        case let .read(host): actions.read(host)
        case nil: return
        }
        entries[index].fixed = true
    }

    func cleared() {
        entries = []
        errors = 0
        requests = [:]
        said = [:]
        selected = nil
    }

    /// The whole log as text, for a file.
    func exported() -> String {
        entries.map(\.exported).joined()
    }

    private func settle(_ event: TrafficEvent) {
        switch event {
        case let .response(id, status):
            change(id) {
                $0.status = Int(status)
                $0.end = .answered
            }
        case let .answered(id, status, author):
            change(id) {
                $0.status = Int(status)
                $0.author = author
                $0.end = .answered
            }
        case let .dropped(id, author):
            change(id) {
                $0.author = author
                $0.end = .dropped
            }
        case let .stalled(id, author):
            change(id) {
                $0.author = author
                $0.end = .stalled
            }
        case let .held(id, _, _):
            change(id) { $0.end = .held }
        case let .gaveUp(id):
            change(id) { $0.end = .gaveUp }
        case let .failed(id, reason):
            change(id) { $0.end = .failed(reason) }
        case let .done(id, duration, _, _):
            change(id) { $0.duration = duration }
        default:
            break
        }
    }

    private func note(_ event: TrafficEvent, now: Date) {
        switch event {
        case let .passedThrough(host, listed):
            // A host the user lists as pass through is theirs to know about.
            guard !listed, said["read \(host)"] == nil else { return }
            said["read \(host)"] = append(.notRead(host: host), at: now)
        case let .refused(host, _, _, trusted):
            if let id = said["refused \(host)"], let index = place(of: id) {
                // Learnt since: the device does trust the certificate.
                if trusted {
                    entries[index].kind = .refused(host: host, trusted: true)
                }
                return
            }
            said["refused \(host)"] = append(.refused(host: host, trusted: trusted), at: now)
        case let .blocked(host):
            _ = append(.blocked(host: host), at: now)
        case let .projectProblem(reason):
            _ = append(.project(reason: reason), at: now)
        default:
            noteDevice(event, now: now)
        }
    }

    private func noteDevice(_ event: TrafficEvent, now: Date) {
        switch event {
        case let .deviceAsks(address, name):
            if let id = said["asks \(address)"], let index = place(of: id) {
                entries[index].kind = .asks(name: name, address: address)
                return
            }
            said["asks \(address)"] = append(.asks(name: name, address: address), at: now)
        case let .deviceJoined(address, name):
            _ = append(.joined(name: name, address: address), at: now)
        default:
            break
        }
    }

    private func append(_ kind: LogEntry.Kind, at time: Date, device: String? = nil) -> Int {
        let entry = LogEntry(id: nextID, time: time, kind: kind, device: device)
        nextID += 1
        entries.append(entry)
        if entry.level == .error {
            errors += 1
        }
        return entry.id
    }

    /// The ids only grow and lines leave from the start, so the place of one is its distance
    /// from the first.
    private func place(of id: Int) -> Int? {
        guard let first = entries.first?.id, id >= first, id - first < entries.count else { return nil }
        return id - first
    }

    private func change(_ request: UInt64, _ change: (inout LogEntry.Request) -> Void) {
        guard let id = requests[request], let index = place(of: id), var found = entries[index].request else {
            return
        }
        let before = entries[index].level
        change(&found)
        entries[index].kind = .request(found)
        let level = entries[index].level
        if level != before {
            errors += level == .error ? 1 : before == .error ? -1 : 0
        }
    }

    private func trim() {
        let extra = entries.count - Self.limit
        guard extra > 0 else { return }
        errors -= entries.prefix(extra).count { $0.level == .error }
        entries.removeFirst(extra)
        let first = entries[0].id
        requests = requests.filter { $0.value >= first }
        said = said.filter { $0.value >= first }
    }
}
