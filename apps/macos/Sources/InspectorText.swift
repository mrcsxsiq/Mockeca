import Foundation

/// A line of the timing of a request: where its bar starts and how long it is, as parts of the whole.
struct TimingBar: Identifiable, Equatable {
    let id: Int
    let name: String
    let time: String
    let start: Double
    let length: Double
    let kind: PhaseKind

    static func bars(_ phases: [PhaseDetails]) -> [TimingBar] {
        let total = Double(max(1, phases.reduce(0) { $0 + $1.micros }))
        var before: UInt64 = 0
        return phases.enumerated().map { index, phase in
            let bar = TimingBar(
                id: index,
                name: name(phase.kind),
                time: time(micros: phase.micros),
                start: Double(before) / total,
                length: Double(phase.micros) / total,
                kind: phase.kind
            )
            before += phase.micros
            return bar
        }
    }

    static func time(micros: UInt64) -> String {
        micros < 1000
            ? String(localized: "<1 ms")
            : TrafficRow.durationText(milliseconds: (micros + 500) / 1000)
    }

    private static func name(_ kind: PhaseKind) -> String {
        switch kind {
        case .held: String(localized: "Held")
        case .dns: String(localized: "DNS")
        case .connect: String(localized: "Connect")
        case .tls: String(localized: "TLS")
        case .send: String(localized: "Send")
        case .wait: String(localized: "Wait")
        case .mockeca: String(localized: "Mockeca")
        case .delay: String(localized: "Delay")
        case .download: String(localized: "Download")
        }
    }
}

/// One line under the timing, such as the protocol.
struct Fact: Identifiable, Equatable {
    let name: String
    let value: String

    var id: String {
        name
    }
}

extension TrafficRow {
    /// Why there is no answer to show.
    var noAnswerText: String {
        switch outcome {
        case .held: String(localized: "No response yet. It is stopped at a breakpoint.")
        case .waiting: String(localized: "No response yet.")
        case .stalled: String(localized: "No response: the request is kept waiting, on purpose.")
        case .dropped: String(localized: "The connection was closed with no answer, on purpose.")
        case .gaveUp: String(localized: "The app closed the connection before there was an answer.")
        case let .failed(reason): reason
        default: String(localized: "No response.")
        }
    }

    /// What the timing says in words. Only what is known.
    func facts(_ details: ExchangeDetails) -> [Fact] {
        let noBody = String(localized: "No body")
        let total = outcome == .held ? String(localized: "Stopped at a breakpoint") : durationText
        var serverIP = details.serverIp
        if serverIP == nil, author != nil {
            serverIP = String(localized: "The server was not called")
        }
        // The size of an answer is known once the app has all of it.
        let received = duration == nil
            ? nil
            : details.response.map { $0.message.size == 0 ? noBody : Self.sizeText(bytes: $0.message.size) }
        let all: [(String, String?)] = [
            (String(localized: "Total"), total),
            (String(localized: "Answered by"), answeredByText),
            (String(localized: "Protocol"), details.protocol),
            (String(localized: "Server IP"), serverIP),
            (
                String(localized: "Sent"),
                details.request.size == 0 ? noBody : Self.sizeText(bytes: details.request.size)
            ),
            (String(localized: "Received"), received),
        ]
        return all.compactMap { name, value in
            guard let value, !value.isEmpty else { return nil }
            return Fact(name: name, value: value)
        }
    }
}
