import Foundation
import Observation

/// What the first run asks of macOS and of the engine.
@MainActor
struct SetupActions {
    var trusted: () async -> Bool
    /// Returns whether the certificate is trusted now; a failure is told by the app.
    var trust: () async -> Bool
    var reachDevices: () async -> Void
    var notificationsAllowed: () async -> Bool
    var allowNotifications: () async -> Bool

    static let none = SetupActions(
        trusted: { false },
        trust: { false },
        reachDevices: {},
        notificationsAllowed: { false },
        allowNotifications: { false }
    )
}

enum SetupStep: CaseIterable, Identifiable {
    case certificate, localNetwork, notifications

    var id: Self {
        self
    }
}

/// The permissions asked once, on the first run of this Mac (screen 31).
@MainActor @Observable
final class SetupModel {
    private static let seenKey = "setupSeen"
    /// macOS does not say whether devices may reach the app: what is kept is that it was asked.
    private static let reachedKey = "setupAskedLocalNetwork"

    var actions = SetupActions.none
    var showing = false
    private(set) var done: Set<SetupStep> = []
    /// The step macOS is asking about.
    private(set) var working: SetupStep?

    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    var left: Int {
        SetupStep.allCases.count - done.count
    }

    /// Reads what is done already, and shows the screen on the first run only.
    func start() async {
        await load()
        if !defaults.bool(forKey: Self.seenKey), left > 0 {
            showing = true
        }
    }

    /// Opened again from the menu.
    func open() async {
        await load()
        showing = true
    }

    func close() {
        defaults.set(true, forKey: Self.seenKey)
        showing = false
    }

    func run(_ step: SetupStep) async {
        guard working == nil else { return }
        working = step
        defer { working = nil }
        switch step {
        case .certificate:
            await set(step, done: actions.trust())
        case .localNetwork:
            await actions.reachDevices()
            defaults.set(true, forKey: Self.reachedKey)
            set(step, done: true)
        case .notifications:
            await set(step, done: actions.allowNotifications())
        }
    }

    private func load() async {
        await set(.certificate, done: actions.trusted())
        set(.localNetwork, done: defaults.bool(forKey: Self.reachedKey))
        await set(.notifications, done: actions.notificationsAllowed())
    }

    private func set(_ step: SetupStep, done isDone: Bool) {
        if isDone {
            done.insert(step)
        } else {
            done.remove(step)
        }
    }
}
