import Foundation

/// What the log says about each of its lines.
extension LogEntry {
    var timeText: String {
        time.formatted(.dateTime.hour(.twoDigits(amPM: .omitted)).minute().second())
    }

    var durationText: String {
        request?.duration.map { TrafficRow.durationText(milliseconds: $0) } ?? ""
    }

    var levelText: String {
        switch level {
        case .info: String(localized: "Info")
        case .warning: String(localized: "Warn")
        case .error: String(localized: "Error")
        }
    }

    var title: String {
        switch kind {
        case let .request(request): "\(request.method) \(request.path)"
        case .listening: String(localized: "Proxy started")
        case .connected: String(localized: "Device connected")
        case .asks: String(localized: "A device asks to use the proxy")
        case .joined: String(localized: "A device joined the proxy")
        case let .refused(host, _): String(localized: "HTTPS rejected at \(host)")
        case let .notRead(host): String(localized: "\(host) is not read")
        case let .blocked(host): String(localized: "\(host) is blocked")
        case .project: String(localized: "The project could not be read")
        }
    }

    var summary: String {
        switch kind {
        case let .request(request): "\(title): \(request.outcomeText)"
        case let .listening(port): String(localized: "Proxy listening on port \(String(port))")
        case let .connected(names): String(localized: "Connected: \(names.joined(separator: ", "))")
        case let .asks(name, address): String(localized: "\(name) (\(address)) asks to use the proxy")
        case let .joined(name, address): String(localized: "\(name) (\(address)) uses the proxy")
        case let .refused(host, _): String(localized: "\(host) rejected the Mockeca certificate")
        case let .notRead(host): String(localized: "\(host) passed through, not read")
        case let .blocked(host): String(localized: "A connection to \(host) was blocked")
        case let .project(reason): String(localized: "The project could not be read: \(reason)")
        }
    }

    var why: String {
        switch kind {
        case let .request(request): request.why
        case .listening: String(localized: "Devices connected to Mockeca send their traffic here.")
        case .connected: String(localized: "Their traffic now goes through Mockeca.")
        case .asks: String(localized: "It uses the proxy only after you allow it.")
        case .joined: String(localized: "Every device may use the proxy, as set in Settings, Security.")
        case let .refused(_, trusted): Self.whyRefused(trusted: trusted)
        case .notRead: String(localized: "Its traffic goes to the server unseen until you read this host.")
        case .blocked: String(localized: "This host is set to be blocked.")
        case .project: String(localized: "What was read before stays in use.")
        }
    }

    var fixText: String? {
        switch fix {
        case .passThrough:
            if fixed {
                String(localized: "Host passes through, not read")
            } else {
                String(localized: "Pass This Host Through")
            }
        case .read:
            if fixed {
                String(localized: "Host is read from now on")
            } else {
                String(localized: "Read This Host")
            }
        case nil: nil
        }
    }

    private static func whyRefused(trusted: Bool) -> String {
        if trusted {
            return String(localized: """
            The app only accepts the original certificate of this server (certificate pinning). You can let \
            this host pass through without being read.
            """)
        }
        return String(localized: """
        The device does not trust the Mockeca certificate, or the app only accepts the original one. \
        Install the certificate, or let this host pass through without being read.
        """)
    }

    /// The line and what the search looks in.
    var line: String {
        [timeText, levelText, summary, durationText].filter { !$0.isEmpty }.joined(separator: "  ")
    }

    var exported: String {
        let steps = request.map { request in
            request.lines.map { line in
                "    \(TrafficRow.durationText(milliseconds: line.after))  \(line.text(of: request, from: device))\n"
            }
        }
        return "\(line)\n\(steps?.joined() ?? "")"
    }
}

extension LogEntry.Request {
    /// What happened, in the words of one line.
    var outcomeText: String {
        switch end {
        case .open: String(localized: "waiting for the answer")
        case .held: String(localized: "held at a breakpoint")
        case .gaveUp: String(localized: "the app gave up before your response")
        case .failed: String(localized: "could not reach the server")
        case .dropped: String(localized: "connection dropped by \(authorText)")
        case .stalled: String(localized: "no answer, on purpose, by \(authorText)")
        case .answered: answeredText
        }
    }

    var why: String {
        switch end {
        case .open: String(localized: "No answer yet.")
        case .held: String(localized: "Waiting for you at the breakpoint.")
        case .gaveUp:
            String(localized: "The app stopped waiting. Raise its timeout in the debug build to get more time.")
        case let .failed(reason): String(localized: "The server could not be reached: \(reason)")
        case .dropped: String(localized: "The connection was closed with no answer, on purpose.")
        case .stalled: String(localized: "The request is kept and never answered, on purpose.")
        case .answered: answeredWhy
        }
    }

    private var reachedServer: Bool {
        lines.contains { $0.step == .forwarded }
    }

    /// The status the server sent, when a rule or a breakpoint then changed it.
    private var serverStatus: Int? {
        for line in lines {
            if case let .received(status) = line.step {
                return Int(status)
            }
        }
        return nil
    }

    private var authorText: String {
        switch author {
        case let .mock(name): String(localized: "mock \(name)")
        case let .rule(name): String(localized: "rule \(name)")
        case let .scenario(name): String(localized: "scenario \(name)")
        case .popup: String(localized: "your answer at the breakpoint")
        case .noMock: String(localized: "the unmatched policy")
        case .network: String(localized: "the network of the device")
        case nil: String(localized: "the server")
        }
    }

    private var answeredText: String {
        let status = String(status ?? 0)
        if case let .rule(name) = author, let first = serverStatus, String(first) != status {
            return String(localized: "\(String(first)) became \(status) by rule \(name)")
        }
        return String(localized: "\(status) from \(authorText)")
    }

    private var answeredWhy: String {
        switch author {
        case nil: String(localized: "Passed straight through to the server.")
        case .rule:
            if reachedServer {
                String(localized: "The server answered, and a rule changed the response.")
            } else {
                String(localized: "A rule changed the response. Nothing reached the server.")
            }
        case .popup: String(localized: "Answered by what you set at the breakpoint.")
        case .noMock: String(localized: "There is no mock for this request, so the unmatched policy answered.")
        default: String(localized: "Answered by a mock. Nothing reached the server.")
        }
    }
}

extension LogEntry.Line {
    enum Tone {
        case plain, simulated, error
    }

    var tone: Tone {
        switch step {
        case .mocked, .changed, .requestBreakpoint(true), .responseBreakpoint(true): .simulated
        case let .rule(name): name == nil ? .plain : .simulated
        case let .delivered(delay): delay > 0 ? .simulated : .plain
        default: .plain
        }
    }

    func text(of request: LogEntry.Request, from device: String?) -> String {
        switch step {
        case .host:
            String(localized: "Request received from \(device ?? String(localized: "this Mac")) for \(request.host)")
        case let .endpoint(id):
            id.map { String(localized: "Saved endpoint \($0)") } ?? String(localized: "No saved endpoint")
        case .requestBreakpoint, .responseBreakpoint: Self.breakpoint(step)
        case let .choice(author): Self.text(of: author)
        case .forwarded: String(localized: "Sent to \(request.host)")
        case let .received(status): String(localized: "The server answered \(String(status))")
        case let .mocked(name): String(localized: "Mock \(name) answers")
        case let .rule(name):
            name.map { String(localized: "Rule \($0) matched") } ?? String(localized: "No rule matched")
        case let .changed(status, body, wait, dropped):
            Self.changes(status: status, body: body, wait: wait, dropped: dropped)
        case let .delivered(delay): Self.delivered(request, after: delay)
        }
    }

    private static func breakpoint(_ step: LogStep) -> String {
        switch step {
        case .requestBreakpoint(true): String(localized: "Stopped at the request breakpoint")
        case .requestBreakpoint: String(localized: "No breakpoint on the request")
        case .responseBreakpoint(true): String(localized: "Stopped at the response breakpoint")
        default: String(localized: "No breakpoint on the response")
        }
    }

    private static func text(of author: ChosenBy?) -> String {
        switch author {
        case .popup: String(localized: "Answered at the popup")
        case let .deviceScenario(name): String(localized: "Scenario \(name) of the device chooses")
        case let .scenario(name): String(localized: "Scenario \(name) chooses")
        case .endpoint: String(localized: "The endpoint's own mode chooses")
        case .unmatched: String(localized: "The unmatched policy chooses")
        case nil: String(localized: "Mocks are off")
        }
    }

    private static func changes(status: UInt16?, body: Bool, wait: UInt64, dropped: Bool) -> String {
        if dropped {
            return String(localized: "The rule drops the connection")
        }
        var parts: [String] = []
        if let status {
            parts.append(String(localized: "status set to \(String(status))"))
        }
        if body {
            parts.append(String(localized: "body changed"))
        }
        if wait > 0 {
            parts.append(String(localized: "\(TrafficRow.durationText(milliseconds: wait)) added"))
        }
        return String(localized: "The rule: \(parts.joined(separator: ", "))")
    }

    private static func delivered(_ request: LogEntry.Request, after delay: UInt64) -> String {
        guard let status = request.status, request.end == .answered else {
            return String(localized: "The connection was closed with no answer")
        }
        if delay > 0 {
            let time = TrafficRow.durationText(milliseconds: delay)
            return String(localized: "The app received \(String(status)) after a delay of \(time)")
        }
        return String(localized: "The app received \(String(status))")
    }
}
