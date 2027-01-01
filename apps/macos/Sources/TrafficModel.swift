import Foundation
import Observation

/// A line of the traffic table: a request to a host that is read, or a host that is not.
struct TrafficRow: Identifiable, Equatable {
    enum Outcome: Equatable {
        case waiting
        /// Stopped at a breakpoint.
        case held
        /// The app closed the connection while the request was held.
        case gaveUp
        case answered(Int)
        /// Simulated: by a mock, a rule, a scenario or the JSON the user typed.
        case mocked(Int, AnsweredBy)
        /// The connection was closed with no answer, on purpose.
        case dropped(AnsweredBy)
        /// Kept without an answer, on purpose.
        case stalled(AnsweredBy)
        case failed(String)
        case notRead
        /// The user asked to read the host; it applies to its next connection.
        case readFromNowOn
    }

    let id: Int
    let time: Date
    let method: String
    let host: String
    let path: String
    var outcome: Outcome

    /// Where a breakpoint for requests like this one goes. A host that is not read has none.
    var breakpoint: Breakpoint? {
        method.isEmpty ? nil : Breakpoint(method: method, host: host, path: String(path.prefix { $0 != "?" }))
    }
}

/// Requests are held by method, host and path; the query does not count.
struct Breakpoint: Hashable {
    let method: String
    let host: String
    let path: String
}

/// A request waiting for the user.
struct HeldRequest: Identifiable, Equatable {
    let id: UInt64
    let method: String
    let host: String
    let path: String
    let since: Date
    /// With the answer ready, and not before the server.
    var atResponse = false
    /// By a breakpoint set in the app, and not one of the project.
    var removable = true
    var gaveUp = false
}

/// What the table shows, oldest first.
@MainActor @Observable
final class TrafficModel {
    /// The oldest rows go away past this many (SPEC section 9).
    static let limit = 10000

    private(set) var rows: [TrafficRow] = []
    private(set) var breakpoints: Set<Breakpoint> = []
    /// Oldest first.
    private(set) var held: [HeldRequest] = []
    private var nextID = 0
    /// Row of each request that has no answer yet.
    private var waiting: [UInt64: Int] = [:]
    /// What each of those requests is, even after its row is cleared.
    private var pending: [UInt64: HeldRequest] = [:]
    /// Row of each host that is not read, so that it shows once.
    private var unread: [String: Int] = [:]

    func apply(_ events: [TrafficEvent], now: Date = .now) {
        for event in events {
            switch event {
            case let .request(id, method, _, host, _, target, time):
                waiting[id] = append(time, method, host, target, .waiting)
                pending[id] = HeldRequest(id: id, method: method, host: host, path: target, since: time)
            case let .held(id, atResponse, removable):
                hold(id, atResponse: atResponse, removable: removable, now: now)
            case let .gaveUp(id):
                giveUp(id)
            case .answered, .dropped, .stalled:
                simulate(event)
            case let .response(id, status):
                finish(id, .answered(Int(status)))
            case let .failed(id, reason):
                finish(id, .failed(reason))
            case let .passedThrough(host, listed):
                if !listed, unread[host] == nil {
                    unread[host] = append(now, "", host, "", .notRead)
                }
            case .blocked, .projectProblem, .projectChanged:
                // Nothing in the app blocks a host yet, and what happens to the project is not a row.
                break
            }
        }
        trim()
    }

    /// The rows that are requests, and not hosts that are not read.
    var requestCount: Int {
        rows.count { !$0.method.isEmpty }
    }

    func setBreakpoint(_ breakpoint: Breakpoint, enabled: Bool) {
        if enabled {
            breakpoints.insert(breakpoint)
        } else {
            breakpoints.remove(breakpoint)
        }
    }

    /// The user decided about a held request, or closed the one the app gave up on.
    func release(_ id: UInt64) {
        guard let index = held.firstIndex(where: { $0.id == id }) else { return }
        if !held[index].gaveUp {
            update(waiting[id], to: .waiting)
        }
        held.remove(at: index)
    }

    func markRead(host: String) {
        update(unread[host], to: .readFromNowOn)
    }

    func clear() {
        rows = []
        waiting = [:]
        unread = [:]
    }

    /// What the project, or the user, did in place of the server.
    private func simulate(_ event: TrafficEvent) {
        switch event {
        case let .answered(id, status, author):
            finish(id, .mocked(Int(status), author))
        case let .dropped(id, author):
            finish(id, .dropped(author))
        case let .stalled(id, author):
            update(waiting[id], to: .stalled(author))
        default:
            break
        }
    }

    private func hold(_ id: UInt64, atResponse: Bool, removable: Bool, now: Date) {
        update(waiting[id], to: .held)
        guard let request = pending[id] else { return }
        held.append(
            HeldRequest(
                id: id,
                method: request.method,
                host: request.host,
                path: request.path,
                since: now,
                atResponse: atResponse,
                removable: removable
            )
        )
    }

    private func giveUp(_ id: UInt64) {
        finish(id, .gaveUp)
        guard let index = held.firstIndex(where: { $0.id == id }) else { return }
        held[index].gaveUp = true
    }

    private func finish(_ id: UInt64, _ outcome: TrafficRow.Outcome) {
        update(waiting.removeValue(forKey: id), to: outcome)
        pending[id] = nil
    }

    private func append(
        _ time: Date,
        _ method: String,
        _ host: String,
        _ path: String,
        _ outcome: TrafficRow.Outcome
    ) -> Int {
        let row = TrafficRow(id: nextID, time: time, method: method, host: host, path: path, outcome: outcome)
        rows.append(row)
        nextID += 1
        return row.id
    }

    /// Ids grow by one with each row, so the place of a row follows from the first one.
    private func update(_ id: Int?, to outcome: TrafficRow.Outcome) {
        guard let id, let first = rows.first?.id, id >= first else { return }
        rows[id - first].outcome = outcome
    }

    private func trim() {
        let extra = rows.count - Self.limit
        guard extra > 0 else { return }
        rows.removeFirst(extra)
        let first = rows[0].id
        waiting = waiting.filter { $0.value >= first }
        unread = unread.filter { $0.value >= first }
    }
}
