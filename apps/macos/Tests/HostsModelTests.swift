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

/// The engine of the tab: a list, and what was asked of it.
@MainActor
private final class FakeHosts {
    var listed: [ListedHost] = []
    var chosen: [ChosenHost] = []
    var removed: [String] = []
    var project: [String] = []

    var actions: HostActions {
        HostActions(
            list: { self.listed },
            set: {
                self.chosen = $0
                self.removed = $1
            },
            setInProject: {
                self.project.append("\($0) \($1.map(\.stored) ?? "gone")")
                return nil
            }
        )
    }
}

@MainActor
struct HostsModelTests {
    private let store: Store
    private let engine = FakeHosts()
    private let model: HostsModel

    init() throws {
        store = try Store()
        model = HostsModel(defaults: store.defaults)
        model.actions = engine.actions
    }

    private func listed(_ pattern: String, _ origin: HostOrigin) -> ListedHost {
        ListedHost(pattern: pattern, choice: .passThrough, origin: origin)
    }

    @Test func aHostIsAddedToBeRead() {
        model.typed = " *.Shop.Example "
        model.add()

        #expect(engine.chosen == [ChosenHost(pattern: "*.shop.example", choice: .read)])
        #expect(model.typed.isEmpty)
        #expect(model.problem == nil)
    }

    @Test func whatIsNotAHostIsNotAdded() {
        for wrong in ["", "*.", "https://api.example.com", "api.example.com/v1", "two hosts", "a*.example.com"] {
            model.typed = wrong
            model.add()

            #expect(model.problem != nil, "\(wrong)")
        }
        #expect(engine.chosen.isEmpty)
    }

    @Test func choicesAreKeptForTheNextRun() {
        model.record("API.example.com", .read)
        model.record("api.example.com", .block)
        model.remove(listed("*.apple.com", .default))

        let next = HostsModel(defaults: store.defaults)
        next.actions = engine.actions
        engine.chosen = []
        engine.removed = []
        next.apply()

        #expect(engine.chosen == [ChosenHost(pattern: "api.example.com", choice: .block)])
        #expect(engine.removed == ["*.apple.com"])
    }

    @Test func aHostOfTheProjectIsChangedInTheProject() {
        model.record("api.shop.example", .passThrough)

        model.choose(.block, for: listed("api.shop.example", .project))
        model.remove(listed("api.shop.example", .project))

        #expect(engine.project == ["api.shop.example block", "api.shop.example gone"])
        // What was chosen here before would have won over the project.
        #expect(engine.chosen.isEmpty)
    }

    @Test func aHostTheUserAddedJustGoes() {
        model.record("api.example.com", .read)

        model.remove(listed("api.example.com", .user))

        #expect(engine.chosen.isEmpty)
        #expect(engine.removed.isEmpty)
    }

    @Test func theTabLaysOut() {
        engine.listed = [listed("api.shop.example", .project), listed("*.apple.com", .default)]
        model.reload()

        let view = HostsSettingsView(
            model: model,
            refusal: Refusal(host: "payments.example.com", time: .now),
            passThrough: { _ in }
        )
        let hosted = NSHostingView(rootView: view.frame(width: 640))

        #expect(hosted.fittingSize.width == 640)
        #expect(hosted.fittingSize.height > 300)
    }
}
