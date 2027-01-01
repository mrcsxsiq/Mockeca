import Foundation
import Observation

/// A line of the traffic table: a request to a host that is read, or a host that is not.
struct TrafficRow: Identifiable, Equatable {
    enum Outcome: Equatable {
        case waiting
        case answered(Int)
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
}

/// What the table shows, oldest first.
@MainActor @Observable
final class TrafficModel {
    /// The oldest rows go away past this many (SPEC section 9).
    static let limit = 10000

    private(set) var rows: [TrafficRow] = []
    private var nextID = 0
    /// Row of each request that has no answer yet.
    private var waiting: [UInt64: Int] = [:]
    /// Row of each host that is not read, so that it shows once.
    private var unread: [String: Int] = [:]

    func apply(_ events: [TrafficEvent], now: Date = .now) {
        for event in events {
            switch event {
            case let .request(id, method, _, host, _, target, time):
                waiting[id] = append(time, method, host, target, .waiting)
            case let .response(id, status):
                update(waiting.removeValue(forKey: id), to: .answered(Int(status)))
            case let .failed(id, reason):
                update(waiting.removeValue(forKey: id), to: .failed(reason))
            case let .passedThrough(host, listed):
                if !listed, unread[host] == nil {
                    unread[host] = append(now, "", host, "", .notRead)
                }
            case .blocked:
                // Nothing in the app blocks a host yet.
                break
            }
        }
        trim()
    }

    func markRead(host: String) {
        update(unread[host], to: .readFromNowOn)
    }

    func clear() {
        rows = []
        waiting = [:]
        unread = [:]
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
