import Foundation
@testable import Mockeca
import SwiftUI
import Testing

/// The engine of the tab: what it holds, and what was asked of it.
@MainActor
private final class FakeSecurity {
    var names = [HiddenName(name: "authorization", builtIn: true)]
    var onlyApproved: [Bool] = []
    var refusal: String?
    var renewed = 0

    var actions: SecurityActions {
        SecurityActions(
            names: { self.names },
            setHidden: { name, hidden in
                guard self.refusal == nil else { return self.refusal }
                self.names.removeAll { $0.name == name }
                if hidden {
                    self.names.append(HiddenName(name: name, builtIn: false))
                }
                return nil
            },
            onlyApproved: { self.onlyApproved.append($0) },
            certificate: { "-----BEGIN CERTIFICATE-----" },
            renew: {
                self.renewed += 1
                return self.refusal
            }
        )
    }
}

@MainActor
struct SecurityModelTests {
    private let suite = "app.mockeca.tests.\(UUID().uuidString)"
    private let defaults: UserDefaults
    private let engine = FakeSecurity()
    private let model: SecurityModel

    init() throws {
        defaults = try #require(UserDefaults(suiteName: suite))
        model = SecurityModel(defaults: defaults)
        model.actions = engine.actions
    }

    @Test func onlyApprovedDevicesUntilTheUserSaysOtherwise() {
        #expect(model.onlyApproved)

        model.onlyApproved = false

        #expect(engine.onlyApproved == [false])
        let next = SecurityModel(defaults: defaults)
        next.actions = engine.actions
        next.apply()
        #expect(!next.onlyApproved)
        #expect(engine.onlyApproved == [false, false])
        defaults.removePersistentDomain(forName: suite)
    }

    @Test func aNameIsHiddenAndShownAgain() {
        model.typed = " x-session "
        model.hide()

        #expect(model.names.map(\.name) == ["authorization", "x-session"])
        #expect(model.typed.isEmpty)

        model.show("x-session")

        #expect(model.names.map(\.name) == ["authorization"])
    }

    @Test func anEmptyFieldHidesNothing() {
        model.typed = "   "
        model.hide()

        #expect(engine.names.count == 1)
    }

    @Test func whatTheEngineRefusesStaysInTheField() {
        engine.refusal = "no project is open"
        model.typed = "x-session"
        model.hide()

        #expect(model.problem == "no project is open")
        #expect(model.typed == "x-session")
    }

    @Test func aNewCertificateIsAskedOfTheEngine() async {
        await model.renew()

        #expect(engine.renewed == 1)
        #expect(!model.renewing)
        #expect(model.problem == nil)
    }

    @Test(arguments: [true, false])
    func theTabLaysOut(projectOpen: Bool) {
        engine.names += ["x-session", "client_secret", "refresh_token", "x-very-long-internal-header-name"]
            .map { HiddenName(name: $0, builtIn: false) }
        model.reload()

        let view = SecuritySettingsView(model: model, projectOpen: projectOpen)
        let hosted = NSHostingView(rootView: view.frame(width: 640))

        #expect(hosted.fittingSize.width == 640)
        #expect(hosted.fittingSize.height > 300)
    }
}
