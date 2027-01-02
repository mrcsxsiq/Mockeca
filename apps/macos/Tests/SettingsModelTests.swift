import Foundation
@testable import Mockeca
import SwiftUI
import Testing

/// Settings that live for one test.
private final class Store {
    private let name = "app.mockeca.tests.\(UUID().uuidString)"
    let defaults: UserDefaults

    init() throws {
        defaults = try #require(UserDefaults(suiteName: name))
    }

    deinit {
        defaults.removePersistentDomain(forName: name)
    }
}

/// What the window asked of the app.
@MainActor
private final class Asked {
    var moved: [UInt16] = []
    var companies: [String] = []
    var changed: [String] = []
    var moveFails: String?
    var companyFails: String?
    var atLogin = false

    var actions: SettingsActions {
        SettingsActions(
            move: {
                self.moved.append($0)
                return self.moveFails
            },
            http2: { self.changed.append("http2 \($0)") },
            liveMessages: { self.changed.append("live \($0)") },
            company: {
                self.companies.append($0)
                return self.companyFails
            },
            keep: { self.changed.append("keep \($0)") },
            openAtLogin: {
                self.atLogin = $0
                return nil
            },
            opensAtLogin: { self.atLogin }
        )
    }
}

@MainActor
struct SettingsModelTests {
    private let store: Store
    private let asked = Asked()
    private let settings: SettingsModel

    init() throws {
        store = try Store()
        settings = SettingsModel(defaults: store.defaults)
        settings.actions = asked.actions
    }

    @Test func withNothingChosenTheDesignHolds() {
        #expect(settings.port == 9090)
        #expect(settings.typedPort == "9090")
        #expect(settings.http2)
        #expect(settings.liveMessages)
        #expect(settings.startsCapturing)
        #expect(!settings.turnsOnMacProxy)
        #expect(settings.company.isEmpty)
        #expect(settings.kept == 10000)
    }

    @Test func choicesAreKeptForTheNextRun() async {
        settings.typedPort = "9191"
        await settings.commitPort()
        settings.typedCompany = " proxy.company.example:8080 "
        settings.commitCompany()
        settings.http2 = false
        settings.liveMessages = false
        settings.startsCapturing = false
        settings.turnsOnMacProxy = true
        settings.kept = 50000

        let next = SettingsModel(defaults: store.defaults)

        #expect(next.port == 9191)
        #expect(next.company == "proxy.company.example:8080")
        #expect(!next.http2)
        #expect(!next.liveMessages)
        #expect(!next.startsCapturing)
        #expect(next.turnsOnMacProxy)
        #expect(next.kept == 50000)
    }

    @Test func eachChangeIsPutInForce() {
        settings.http2 = false
        settings.liveMessages = false
        settings.kept = 1000

        #expect(asked.changed == ["http2 false", "live false", "keep 1000"])
    }

    @Test func aPortOutOfRangeIsNotAskedFor() async {
        for wrong in ["80", "70000", "", "port"] {
            settings.typedPort = wrong
            await settings.commitPort()

            #expect(settings.portProblem != nil, "\(wrong)")
        }
        #expect(asked.moved.isEmpty)
        #expect(settings.port == 9090)
    }

    @Test func aPortThatIsTakenIsToldAndCanBeTriedAgain() async {
        asked.moveFails = "In use by another program"
        settings.typedPort = "9191"
        await settings.commitPort()

        #expect(settings.portProblem == "In use by another program")
        #expect(settings.port == 9090)

        asked.moveFails = nil
        await settings.commitPort()

        #expect(settings.portProblem == nil)
        #expect(settings.port == 9191)
        #expect(asked.moved == [9191, 9191])
    }

    @Test func thePortInUseIsNotAskedForAgain() async {
        await settings.commitPort()

        #expect(asked.moved.isEmpty)
    }

    @Test func aCompanyProxyThatIsNotOneIsNotKept() {
        asked.companyFails = "write the company proxy as host:port"
        settings.typedCompany = "proxy"
        settings.commitCompany()

        #expect(settings.companyProblem == asked.companyFails)
        #expect(settings.company.isEmpty)
        #expect(SettingsModel(defaults: store.defaults).company.isEmpty)
    }

    @Test func openingAtLoginFollowsWhatMacOSSays() {
        settings.openAtLogin(true)

        #expect(settings.opensAtLogin)
        #expect(asked.atLogin)
    }

    @Test func theProxyTabLaysOut() {
        let view = NSHostingView(rootView: ProxySettingsView(model: settings).frame(width: 640))

        #expect(view.fittingSize.width == 640)
        #expect(view.fittingSize.height > 200)
    }
}
