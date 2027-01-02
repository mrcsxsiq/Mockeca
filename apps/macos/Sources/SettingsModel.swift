import Foundation
import Observation

/// What the Settings window asks of the app.
@MainActor
struct SettingsActions {
    /// Moves the proxy to another port; the reason when it could not.
    var move: (UInt16) async -> String?
    var http2: (Bool) -> Void
    var liveMessages: (Bool) -> Void
    /// Sets the company proxy; the reason when it could not.
    var company: (String) -> String?
    var keep: (Int) -> Void
    /// Opens Mockeca at login or not; the reason when macOS refused.
    var openAtLogin: (Bool) -> String?
    var opensAtLogin: () -> Bool

    static let none = SettingsActions(
        move: { _ in nil },
        http2: { _ in },
        liveMessages: { _ in },
        company: { _ in nil },
        keep: { _ in },
        openAtLogin: { _ in nil },
        opensAtLogin: { false }
    )
}

/// The choices of the Settings window, kept between runs (screen 26).
@MainActor @Observable
final class SettingsModel {
    /// The default port of SPEC section 12.
    static let defaultPort: UInt16 = 9090
    static let ports: ClosedRange<Int> = 1024 ... 65535
    static let keptChoices = [1000, 10000, 50000]

    private enum Key {
        static let port = "settings.port"
        static let http2 = "settings.http2"
        static let liveMessages = "settings.liveMessages"
        static let startsCapturing = "settings.startsCapturing"
        static let turnsOnMacProxy = "settings.turnsOnMacProxy"
        static let company = "settings.companyProxy"
        static let kept = "settings.kept"
    }

    var actions = SettingsActions.none {
        didSet { opensAtLogin = actions.opensAtLogin() }
    }

    private let defaults: UserDefaults

    /// The port the proxy is asked to listen on.
    private(set) var port: UInt16
    /// What is in the field of the port.
    var typedPort: String
    private(set) var portProblem: String?

    var http2: Bool {
        didSet {
            defaults.set(http2, forKey: Key.http2)
            actions.http2(http2)
        }
    }

    var liveMessages: Bool {
        didSet {
            defaults.set(liveMessages, forKey: Key.liveMessages)
            actions.liveMessages(liveMessages)
        }
    }

    var startsCapturing: Bool {
        didSet { defaults.set(startsCapturing, forKey: Key.startsCapturing) }
    }

    var turnsOnMacProxy: Bool {
        didSet { defaults.set(turnsOnMacProxy, forKey: Key.turnsOnMacProxy) }
    }

    /// Kept by macOS, not here.
    private(set) var opensAtLogin = false
    private(set) var loginProblem: String?

    /// The company proxy in force.
    private(set) var company: String
    var typedCompany: String
    private(set) var companyProblem: String?

    var kept: Int {
        didSet {
            defaults.set(kept, forKey: Key.kept)
            actions.keep(kept)
        }
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        let saved = defaults.integer(forKey: Key.port)
        let port = Self.ports.contains(saved) ? UInt16(saved) : Self.defaultPort
        self.port = port
        typedPort = String(port)
        http2 = defaults.object(forKey: Key.http2) as? Bool ?? true
        liveMessages = defaults.object(forKey: Key.liveMessages) as? Bool ?? true
        startsCapturing = defaults.object(forKey: Key.startsCapturing) as? Bool ?? true
        turnsOnMacProxy = defaults.bool(forKey: Key.turnsOnMacProxy)
        let company = defaults.string(forKey: Key.company) ?? ""
        self.company = company
        typedCompany = company
        let kept = defaults.integer(forKey: Key.kept)
        self.kept = Self.keptChoices.contains(kept) ? kept : TrafficModel.limit
    }

    /// Moves the proxy to the port that was typed.
    func commitPort() async {
        guard let number = Int(typedPort.trimmingCharacters(in: .whitespaces)), Self.ports.contains(number) else {
            portProblem = String(localized: "Use a number between 1024 and 65535")
            return
        }
        let wanted = UInt16(number)
        // The same port is tried again when the proxy could not open it.
        guard wanted != port || portProblem != nil else { return }
        portProblem = await actions.move(wanted)
        if portProblem == nil {
            port = wanted
            defaults.set(number, forKey: Key.port)
        }
    }

    /// The port could not be opened when the app started.
    func portFailed(_ reason: String) {
        portProblem = reason
    }

    func commitCompany() {
        let wanted = typedCompany.trimmingCharacters(in: .whitespaces)
        guard wanted != company || companyProblem != nil else { return }
        companyProblem = actions.company(wanted)
        if companyProblem == nil {
            company = wanted
            defaults.set(wanted, forKey: Key.company)
        }
    }

    func openAtLogin(_ open: Bool) {
        loginProblem = actions.openAtLogin(open)
        opensAtLogin = actions.opensAtLogin()
    }
}
