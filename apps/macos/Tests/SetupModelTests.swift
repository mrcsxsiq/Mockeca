import Foundation
@testable import Mockeca
import Testing

/// Stands for macOS: says what is granted and what was asked.
@MainActor
private final class FakeMac {
    var trusted = false
    var notifications = false
    var passwordGiven = true
    var asked: [SetupStep] = []

    var actions: SetupActions {
        SetupActions(
            trusted: { self.trusted },
            trust: {
                self.asked.append(.certificate)
                self.trusted = self.passwordGiven
                return self.trusted
            },
            reachDevices: { self.asked.append(.localNetwork) },
            notificationsAllowed: { self.notifications },
            allowNotifications: {
                self.asked.append(.notifications)
                self.notifications = true
                return true
            }
        )
    }
}

@MainActor
struct SetupModelTests {
    private let defaults: UserDefaults

    init() throws {
        let name = "setup-\(UUID().uuidString)"
        defaults = try #require(UserDefaults(suiteName: name))
    }

    private func model(_ mac: FakeMac) async -> SetupModel {
        let model = SetupModel(defaults: defaults)
        model.actions = mac.actions
        await model.start()
        return model
    }

    @Test func theFirstRunShowsTheScreenAndNothingIsAskedByItself() async {
        let mac = FakeMac()

        let model = await model(mac)

        #expect(model.showing)
        #expect(model.left == 3)
        #expect(mac.asked.isEmpty)
    }

    @Test func eachStepIsDoneOnItsOwn() async {
        let mac = FakeMac()
        let model = await model(mac)

        await model.run(.notifications)
        await model.run(.localNetwork)

        #expect(model.done == [.notifications, .localNetwork])
        #expect(mac.asked == [.notifications, .localNetwork])

        await model.run(.certificate)

        #expect(model.left == 0)
    }

    @Test func aPasswordThatIsNotGivenLeavesTheStepToDo() async {
        let mac = FakeMac()
        mac.passwordGiven = false
        let model = await model(mac)

        await model.run(.certificate)

        #expect(!model.done.contains(.certificate))
    }

    @Test func leftForLaterItDoesNotShowAgainUntilItIsOpened() async {
        let mac = FakeMac()
        let first = await model(mac)
        await first.run(.localNetwork)
        first.close()

        let second = await model(mac)

        #expect(!second.showing)
        // What macOS cannot tell is remembered.
        #expect(second.done == [.localNetwork])

        await second.open()

        #expect(second.showing)
    }

    @Test func aMacThatIsSetUpIsNotAsked() async {
        let mac = FakeMac()
        mac.trusted = true
        mac.notifications = true
        defaults.set(true, forKey: "setupAskedLocalNetwork")

        let model = await model(mac)

        #expect(!model.showing)
    }
}
