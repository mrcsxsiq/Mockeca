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
        /// The app did not accept the certificate it was shown for the host (SPEC section 13).
        /// `trusted` says that the device accepted it for other requests, so the app pins.
        case refused(trusted: Bool)
        /// The user asked to read the host; it applies to its next connection.
        case readFromNowOn
    }

    var id: Int
    /// What the engine calls this request. A host that is not read has none.
    var request: UInt64?
    let time: Date
    let method: String
    let host: String
    let path: String
    var outcome: Outcome
    /// The port of this Mac it arrived at. A host that is not read has none.
    var via: UInt16?
    /// The name of the device it came from; none for this Mac.
    var device: String?
    /// The address of the device of the network that sent it.
    var from: String?
    /// Milliseconds until the app had the whole answer.
    var duration: UInt64?
    /// Bytes of the body of the answer, as they went.
    var size: UInt64?
    var contentType: String?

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
    /// Stops with the answer ready, and not before the server.
    var atResponse = false

    /// The same place, on one side or the other.
    func atResponse(_ side: Bool) -> Breakpoint {
        Breakpoint(method: method, host: host, path: path, atResponse: side)
    }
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
    /// Seconds the app waited before it gave up.
    var waited = 0

    /// Where requests like this one stop before the server.
    var breakpoint: Breakpoint {
        Breakpoint(method: method, host: host, path: String(path.prefix { $0 != "?" }))
    }
}

/// What the table shows, oldest first.
@MainActor @Observable
final class TrafficModel {
    /// The oldest rows go away past this many (SPEC section 9).
    static let limit = 10000
    /// The rows kept, as chosen in Settings.
    var limit = TrafficModel.limit {
        didSet { trim() }
    }

    private(set) var rows: [TrafficRow] = []
    /// The rows that are requests, and not hosts that are not read. Kept, and not counted each time.
    private(set) var requestCount = 0
    /// The devices that requests of the table came from.
    private(set) var devices: Set<String> = []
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
    /// Row of each host whose certificate was refused, so that it shows once.
    private var refused: [String: Int] = [:]
    /// Row of each request whose answer the app does not have whole yet.
    private var receiving: [UInt64: Int] = [:]
    /// Names of the devices by the port their requests arrive at.
    private var names: [UInt16: String] = [:]
    /// Names of the devices of the network by their address.
    private var addresses: [String: String] = [:]

    func apply(_ events: [TrafficEvent], now: Date = .now) {
        for event in events {
            switch event {
            case let .request(id, method, _, host, _, target, via, from, time):
                var row = TrafficRow(id: 0, time: time, method: method, host: host, path: target, outcome: .waiting)
                row.request = id
                row.via = via
                row.from = from
                // A device of the network that has no name yet is known by its address.
                row.device = from.map { addresses[$0] ?? $0 } ?? names[via]
                let place = append(row)
                waiting[id] = place
                receiving[id] = place
                pending[id] = HeldRequest(id: id, method: method, host: host, path: target, since: time)
            case let .done(id, duration, size, contentType):
                measure(id, duration: duration, size: size, contentType: contentType)
            case let .held(id, atResponse, removable):
                hold(id, atResponse: atResponse, removable: removable, now: now)
            case let .gaveUp(id):
                giveUp(id, now: now)
            case .answered, .dropped, .stalled:
                simulate(event)
            case let .response(id, status):
                finish(id, .answered(Int(status)))
            case let .failed(id, reason):
                finish(id, .failed(reason))
            case .passedThrough, .refused:
                unreadHost(event, now: now)
            // The live messages screen has those of the connections that stay open.
            case .blocked, .projectProblem, .projectChanged, .deviceAsks, .opened, .message, .released,
                 .discarded, .closed, .step:
                // Nothing in the app blocks a host yet, and what happens to the project is not a row.
                break
            }
        }
        trim()
    }

    /// The row with this id, while the table has it.
    func row(_ id: TrafficRow.ID) -> TrafficRow? {
        guard let index = place(of: id), rows.indices.contains(index) else { return nil }
        return rows[index]
    }

    /// The device that sent the request the engine calls `request`.
    func device(of request: UInt64) -> String? {
        rows.last { $0.request == request }?.device
    }

    /// Takes one row out. A host that is not read shows again with its next connection.
    func remove(_ id: TrafficRow.ID) {
        guard let index = place(of: id) else { return }
        let row = rows.remove(at: index)
        if !row.method.isEmpty {
            requestCount -= 1
        }
        waiting = waiting.filter { $0.value != id }
        receiving = receiving.filter { $0.value != id }
        unread = unread.filter { $0.value != id }
        refused = refused.filter { $0.value != id }
        if row.deviceText != nil {
            devices = Set(rows.compactMap(\.deviceText))
        }
    }

    func setBreakpoint(_ breakpoint: Breakpoint, enabled: Bool) {
        if enabled {
            breakpoints.insert(breakpoint)
        } else {
            breakpoints.remove(breakpoint)
        }
    }

    /// The requests that wait for the user, but for `id`. One the app gave up on waits for nothing.
    func waiting(besides id: UInt64) -> [HeldRequest] {
        held.filter { $0.id != id && !$0.gaveUp }
    }

    /// The user decided about a held request, or closed the one the app gave up on.
    func release(_ id: UInt64) {
        guard let index = held.firstIndex(where: { $0.id == id }) else { return }
        if !held[index].gaveUp {
            update(waiting[id], to: .waiting)
        }
        held.remove(at: index)
    }

    /// Names the device whose requests arrive at `port`. A port of its own also names the rows
    /// that came in before its name was known; the port everything else shares does not.
    func name(port: UInt16, _ device: String, ownPort: Bool) {
        names[port] = device
        guard ownPort else { return }
        for index in rows.indices where rows[index].via == port && rows[index].device == nil {
            rows[index].device = device
        }
        devices = Set(rows.compactMap(\.deviceText))
    }

    /// Names the device of the network at `address`, in the rows it already has too.
    func name(address: String, _ device: String) {
        addresses[address] = device
        for index in rows.indices where rows[index].from == address {
            rows[index].device = device
        }
        devices = Set(rows.compactMap(\.deviceText))
    }

    /// What arrives at `port` from now on is of this Mac again.
    func forgetName(port: UInt16) {
        names[port] = nil
    }

    func markRead(host: String) {
        update(unread[host], to: .readFromNowOn)
    }

    func clear() {
        rows = []
        requestCount = 0
        devices = []
        waiting = [:]
        unread = [:]
        refused = [:]
        receiving = [:]
    }

    /// A host that is not read shows once. One the user listed to pass through does not.
    private func passed(through host: String, listed: Bool, now: Date) {
        guard !listed, unread[host] == nil else { return }
        unread[host] = append(TrafficRow(id: 0, time: now, method: "", host: host, path: "", outcome: .notRead))
    }

    /// The user gave up reading `host`: its row is now one of a host that is not read, which can
    /// be read again.
    func markPassedThrough(host: String) {
        guard let id = refused.removeValue(forKey: host) else { return }
        update(id, to: .notRead)
        unread[host] = id
    }

    /// A host shows once while its certificate is refused.
    private func refuse(_ host: String, trusted: Bool, from: String?, via: UInt16, now: Date) {
        if let id = refused[host] {
            // Learnt since: the device does trust the certificate.
            if trusted {
                update(id, to: .refused(trusted: true))
            }
            return
        }
        let outcome = TrafficRow.Outcome.refused(trusted: trusted)
        var row = TrafficRow(id: 0, time: now, method: "", host: host, path: "", outcome: outcome)
        row.via = via
        row.from = from
        row.device = from.map { addresses[$0] ?? $0 } ?? names[via]
        refused[host] = append(row)
    }

    /// What was not read of a host, and why.
    private func unreadHost(_ event: TrafficEvent, now: Date) {
        switch event {
        case let .passedThrough(host, listed):
            passed(through: host, listed: listed, now: now)
        case let .refused(host, from, via, trusted):
            refuse(host, trusted: trusted, from: from, via: via, now: now)
        default:
            break
        }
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

    private func giveUp(_ id: UInt64, now: Date) {
        finish(id, .gaveUp)
        guard let index = held.firstIndex(where: { $0.id == id }) else { return }
        held[index].gaveUp = true
        held[index].waited = max(0, Int(now.timeIntervalSince(held[index].since).rounded()))
    }

    private func finish(_ id: UInt64, _ outcome: TrafficRow.Outcome) {
        update(waiting.removeValue(forKey: id), to: outcome)
        pending[id] = nil
    }

    /// Adds `row` under the next id, and returns it.
    private func append(_ row: TrafficRow) -> Int {
        var row = row
        row.id = nextID
        rows.append(row)
        nextID += 1
        if !row.method.isEmpty {
            requestCount += 1
        }
        if let device = row.deviceText, !devices.contains(device) {
            devices.insert(device)
        }
        return row.id
    }

    /// Ids only grow, so the rows are in their order, with a gap where one was removed.
    private func place(of id: Int?) -> Int? {
        guard let id else { return nil }
        var low = 0
        var high = rows.count
        while low < high {
            let middle = (low + high) / 2
            if rows[middle].id < id {
                low = middle + 1
            } else {
                high = middle
            }
        }
        return low < rows.count && rows[low].id == id ? low : nil
    }

    private func update(_ id: Int?, to outcome: TrafficRow.Outcome) {
        guard let index = place(of: id) else { return }
        rows[index].outcome = outcome
    }

    private func measure(_ id: UInt64, duration: UInt64, size: UInt64, contentType: String?) {
        guard let index = place(of: receiving.removeValue(forKey: id)) else { return }
        rows[index].duration = duration
        rows[index].size = size
        rows[index].contentType = contentType
    }

    private func trim() {
        let extra = rows.count - limit
        guard extra > 0 else { return }
        requestCount -= rows.prefix(extra).count { !$0.method.isEmpty }
        rows.removeFirst(extra)
        let first = rows[0].id
        waiting = waiting.filter { $0.value >= first }
        unread = unread.filter { $0.value >= first }
        refused = refused.filter { $0.value >= first }
        receiving = receiving.filter { $0.value >= first }
    }
}

extension TrafficModel {
    /// What the rows of a device say it is.
    func name(of device: Device) -> String {
        switch device.key {
        case let .network(address): addresses[address] ?? address
        case let .local(port): names[port] ?? String(localized: "This Mac")
        }
    }
}
