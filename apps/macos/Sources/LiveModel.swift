import Foundation
import Observation

/// What the live messages screen asks of the engine.
@MainActor
struct LiveActions {
    /// The whole text of a message; nil for a binary one.
    var text: (UInt64, UInt64) -> String?
    var hold: (Bool) -> Void
    /// Sends a message of the user's own, to the app when `true`.
    var send: (UInt64, Bool, String) -> Bool
    var release: (UInt64, UInt64, String?) -> Bool
    var discard: (UInt64, UInt64) -> Bool
    var drop: (UInt64) -> Bool

    static let none = LiveActions(
        text: { _, _ in nil },
        hold: { _ in },
        send: { _, _, _ in false },
        release: { _, _, _ in false },
        discard: { _, _ in false },
        drop: { _ in false }
    )
}

struct LiveItem: Identifiable, Equatable {
    /// Its number in the connection.
    let id: UInt64
    let time: Date
    let toApp: Bool
    var size: UInt64
    let isText: Bool
    var preview: String
    /// The app has not received it.
    var held: Bool
    let simulated: Bool
}

struct LiveConnection: Identifiable, Equatable {
    /// That of the request that opened it.
    let id: UInt64
    let serverEvents: Bool
    let host: String
    let path: String
    var open = true
    var messages: [LiveItem] = []
}

enum LiveRepeat: CaseIterable, Identifiable {
    case once, everySecond, everyFiveSeconds

    var id: Self {
        self
    }

    var interval: Duration? {
        switch self {
        case .once: nil
        case .everySecond: .seconds(1)
        case .everyFiveSeconds: .seconds(5)
        }
    }
}

/// A message the user is writing.
struct LiveDraft: Equatable {
    var text = ""
    var toApp = true
    var every = LiveRepeat.once
}

/// The connections that stay open and their messages (screen 24).
@MainActor @Observable
final class LiveModel {
    /// As many as the engine keeps of each connection.
    private static let messageLimit = 1000
    private static let closedLimit = 100

    var actions = LiveActions.none
    /// Whether the connections are listed, as chosen in Settings. Nothing is held while not.
    var enabled = true {
        didSet {
            guard !enabled else { return }
            stopRepeating()
            if holding {
                holding = false
            }
            connections = []
            selected = nil
        }
    }

    /// Waits between two sends of a repeated message.
    var pause: (Duration) async throws -> Void = { try await Task.sleep(for: $0) }

    private(set) var connections: [LiveConnection] = []
    var selected: UInt64? {
        didSet {
            guard selected != oldValue else { return }
            selectedMessage = current?.messages.first(where: \.held)?.id
            draft = nil
            refreshText()
        }
    }

    var selectedMessage: UInt64? {
        didSet {
            if selectedMessage != oldValue {
                draft = nil
                refreshText()
            }
        }
    }

    /// Whether the messages of the servers wait to be released.
    var holding = false {
        didSet { actions.hold(holding) }
    }

    /// The text of the message shown, as the user may have edited it.
    var text = ""
    var draft: LiveDraft?
    /// The connection that gets a message again and again.
    private(set) var repeating: UInt64?

    /// The message as it came, and as it was put in the panel.
    private var raw = ""
    private var original = ""
    private var textOf: [UInt64] = []
    private var repeater: Task<Void, Never>?

    var current: LiveConnection? {
        connections.first { $0.id == selected }
    }

    /// The message of the panel: the one chosen, or else the latest.
    var shown: LiveItem? {
        guard let messages = current?.messages else { return nil }
        return messages.first { $0.id == selectedMessage } ?? messages.last
    }

    func apply(_ batch: [TrafficEvent]) {
        for event in batch where enabled {
            switch event {
            case let .opened(id, kind, host, target):
                let path = String(target.prefix { $0 != "?" })
                let serverEvents = kind == .serverEvents
                connections.append(LiveConnection(id: id, serverEvents: serverEvents, host: host, path: path))
                if selected == nil {
                    selected = id
                }
            case let .message(id, seq, toApp, time, size, isText, preview, held, simulated):
                let item = LiveItem(
                    id: seq, time: time, toApp: toApp, size: size, isText: isText,
                    preview: preview, held: held, simulated: simulated
                )
                add(item, to: id)
            case let .released(id, seq, size, preview):
                change(id) { connection in
                    guard let place = connection.messages.firstIndex(where: { $0.id == seq }) else { return }
                    connection.messages[place].held = false
                    connection.messages[place].size = size
                    connection.messages[place].preview = preview
                }
                moveOn(from: id, seq)
            case let .discarded(id, seq):
                change(id) { $0.messages.removeAll { $0.id == seq } }
                moveOn(from: id, seq)
            case let .closed(id):
                change(id) { $0.open = false }
                if repeating == id {
                    stopRepeating()
                }
                trim()
            default:
                break
            }
        }
        refreshText()
    }

    /// The traffic was cleared: what is over goes, and what is open starts again.
    func cleared() {
        connections.removeAll { !$0.open }
        for place in connections.indices {
            connections[place].messages = []
        }
        selectedMessage = nil
        if current == nil {
            selected = connections.first?.id
        }
        refreshText()
    }

    // MARK: - What the user does

    /// Lets the held message shown go on, as it is or as it was edited.
    func release() {
        guard let selected, let shown, shown.held else { return }
        guard text != original else {
            _ = actions.release(selected, shown.id, nil)
            return
        }
        // A message that came compact goes on compact.
        let edited = original == raw ? text : jsonCompacted(text: text) ?? text
        _ = actions.release(selected, shown.id, edited)
    }

    func discard() {
        guard let selected, let shown, shown.held else { return }
        _ = actions.discard(selected, shown.id)
    }

    /// Sends the message shown once more, the same way.
    func resend() {
        guard let selected, let shown, shown.isText else { return }
        _ = actions.send(selected, shown.toApp, raw)
    }

    func compose() {
        draft = LiveDraft()
    }

    func editCopy() {
        guard let shown else { return }
        draft = LiveDraft(text: text, toApp: shown.toApp)
    }

    func send() {
        guard let selected, let draft, let current else { return }
        // A stream of events only goes to the app.
        let toApp = draft.toApp || current.serverEvents
        guard actions.send(selected, toApp, draft.text) else { return }
        self.draft = nil
        selectedMessage = nil
        stopRepeating()
        guard let interval = draft.every.interval else { return }
        repeating = selected
        repeater = Task { [weak self] in
            while let self, await (try? pause(interval)) != nil, !Task.isCancelled {
                guard actions.send(selected, toApp, draft.text) else { break }
            }
            if !Task.isCancelled {
                self?.repeating = nil
            }
        }
    }

    func stopRepeating() {
        repeater?.cancel()
        repeater = nil
        repeating = nil
    }

    func drop() {
        guard let selected else { return }
        _ = actions.drop(selected)
    }

    // MARK: - Keeping the list

    private func add(_ item: LiveItem, to id: UInt64) {
        change(id) { connection in
            connection.messages.append(item)
            if connection.messages.count > Self.messageLimit {
                connection.messages.removeFirst(connection.messages.count - Self.messageLimit)
            }
        }
        // A message that waits is put in front of the user, who is not writing or looking at
        // another.
        if item.held, id == selected, selectedMessage == nil, draft == nil {
            selectedMessage = item.id
        }
    }

    /// Once the message chosen is decided, the next that waits takes its place.
    private func moveOn(from id: UInt64, _ seq: UInt64) {
        guard id == selected, selectedMessage == seq else { return }
        // What was shown may have been edited on the way.
        textOf = []
        if let next = current?.messages.first(where: \.held) {
            selectedMessage = next.id
        } else if current?.messages.contains(where: { $0.id == seq }) != true {
            selectedMessage = nil
        }
    }

    private func change(_ id: UInt64, _ change: (inout LiveConnection) -> Void) {
        guard let place = connections.firstIndex(where: { $0.id == id }) else { return }
        change(&connections[place])
    }

    private func trim() {
        var over = connections.count(where: { !$0.open }) - Self.closedLimit
        connections.removeAll { connection in
            guard over > 0, !connection.open, connection.id != selected else { return false }
            over -= 1
            return true
        }
    }

    /// Reads the text of the message shown, and leaves it alone while it stays the same one.
    private func refreshText() {
        guard let selected, let shown else {
            textOf = []
            text = ""
            raw = ""
            original = ""
            return
        }
        guard textOf != [selected, shown.id] else { return }
        textOf = [selected, shown.id]
        let whole = actions.text(selected, shown.id) ?? ""
        raw = current?.serverEvents == true ? Self.data(ofEvent: whole) : whole
        // What waits is edited indented; what has gone is indented by its viewer.
        original = (shown.held ? jsonFormatted(text: raw) : nil) ?? raw
        text = original
    }

    /// What an event carries, when it is only data: the fields are put back when it is sent.
    static func data(ofEvent event: String) -> String {
        let lines = event.split(separator: "\n", omittingEmptySubsequences: false)
        guard !event.isEmpty, lines.allSatisfy({ $0.hasPrefix("data:") }) else { return event }
        return lines
            .map { line in
                let value = line.dropFirst("data:".count)
                return value.hasPrefix(" ") ? value.dropFirst() : value
            }
            .joined(separator: "\n")
    }
}
