import Foundation
import Observation

/// What the Security tab asks of the engine.
@MainActor
struct SecurityActions {
    var names: () -> [HiddenName]
    /// Hides a name in the open project, or stops to; the reason when it could not.
    var setHidden: (String, Bool) -> String?
    var onlyApproved: (Bool) -> Void
    /// The certificate devices install, as PEM.
    var certificate: () -> String?
    /// Disconnects the devices and makes another certificate; the reason when it could not.
    var renew: () async -> String?

    static let none = SecurityActions(
        names: { [] },
        setHidden: { _, _ in nil },
        onlyApproved: { _ in },
        certificate: { nil },
        renew: { nil }
    )
}

/// The Security tab of the Settings window (screen 28).
@MainActor @Observable
final class SecurityModel {
    private static let onlyApprovedKey = "settings.onlyApproved"

    var actions = SecurityActions.none
    private let defaults: UserDefaults

    private(set) var names: [HiddenName] = []
    /// What is in the field of a name to hide.
    var typed = ""
    private(set) var problem: String?
    private(set) var renewing = false
    var onlyApproved: Bool {
        didSet {
            defaults.set(onlyApproved, forKey: Self.onlyApprovedKey)
            actions.onlyApproved(onlyApproved)
        }
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        onlyApproved = defaults.object(forKey: Self.onlyApprovedKey) as? Bool ?? true
    }

    /// Reads the names again, as after opening a project.
    func reload() {
        names = actions.names()
    }

    /// Puts what was chosen in force.
    func apply() {
        actions.onlyApproved(onlyApproved)
        reload()
    }

    func hide() {
        let name = typed.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        problem = actions.setHidden(name, true)
        if problem == nil {
            typed = ""
        }
        reload()
    }

    func show(_ name: String) {
        problem = actions.setHidden(name, false)
        reload()
    }

    func renew() async {
        guard !renewing else { return }
        renewing = true
        problem = await actions.renew()
        renewing = false
    }
}
