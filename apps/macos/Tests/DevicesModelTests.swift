import Foundation
@testable import Mockeca
import Testing

/// Stands for the engine: keeps what was chosen for each device.
@MainActor
private final class FakeDevices {
    var known: [DeviceInfo] = []
    var options: [DeviceKey: DeviceOptions] = [:]
    var refuses = false

    var actions: DeviceActions {
        DeviceActions(
            known: { self.known },
            options: { self.options[$0] ?? .initial },
            set: { key, options in
                guard !self.refuses else { return false }
                self.options[key] = options
                return true
            },
            rename: { address, name in
                self.known = self.known.map { device in
                    guard device.address == address else { return device }
                    return DeviceInfo(address: address, name: name, allowed: device.allowed)
                }
                return true
            },
            forget: { address in
                self.known.removeAll { $0.address == address }
                return true
            },
            allow: { _, _ in true }
        )
    }
}

@MainActor
struct DevicesModelTests {
    private static let phone = DeviceKey.network(address: "192.0.2.31")
    private static let mac = DeviceKey.local(port: 9090)

    private func request(from address: String? = nil, via port: UInt16 = 9090, scheme: String = "https")
        -> TrafficEvent
    {
        .request(
            id: 1,
            method: "GET",
            scheme: scheme,
            host: "api.example.com",
            port: nil,
            target: "/",
            via: port,
            from: address,
            at: Date(timeIntervalSince1970: 0)
        )
    }

    private func model(_ fake: FakeDevices) async -> DevicesModel {
        let model = DevicesModel()
        model.actions = fake.actions
        model.listening(on: 9090)
        await model.load()
        return model
    }

    @Test func thisMacShowsOnceItSendsAndEmulatorsOnceConnected() async {
        let model = await model(FakeDevices())
        #expect(model.devices.isEmpty)

        model.apply([request()])
        model.connected(port: 9091, name: "Pixel 8")

        #expect(model.devices.map(\.name) == ["This Mac", "Pixel 8"])
        #expect(model.devices.map(\.kind) == [.thisMac, .android])

        // The simulators arrive where this Mac does: they are not another device.
        model.connected(port: 9090, name: "iPhone 17")

        #expect(model.devices.count == 2)

        model.disconnected()

        #expect(model.devices.map(\.name) == ["This Mac"])
    }

    @Test func requestsAreCountedAndStartAgainWithAnEmptyTable() async {
        let fake = FakeDevices()
        fake.known = [DeviceInfo(address: "192.0.2.31", name: "iPhone, iOS 26", allowed: true)]
        let model = await model(fake)

        model.apply([request(from: "192.0.2.31"), request(from: "192.0.2.31", scheme: "http")])

        #expect(model.devices.map(\.kind) == [.iPhone])
        #expect(model.seen[Self.phone]?.requests == 2)
        #expect(model.seen[Self.phone]?.readHTTPS == true)

        model.cleared()

        #expect(model.seen[Self.phone]?.requests == 0)
    }

    @Test func aCertificateThatIsRefusedShowsUntilItIsTestedAgain() async {
        let model = await model(FakeDevices())

        model.apply([.refused(host: "api.example.com", from: nil, via: 9090, trusted: false)])

        #expect(model.seen[Self.mac]?.rejected == true)

        model.testAgain(Self.mac)

        #expect(model.seen[Self.mac]?.rejected == false)

        // A device that accepted the certificate only has an app that pins.
        model.apply([.refused(host: "bank.example.com", from: nil, via: 9090, trusted: true)])

        #expect(model.seen[Self.mac]?.rejected == false)
    }

    @Test func aChoiceStaysOnlyWhenTheEngineTakesIt() async {
        let fake = FakeDevices()
        let model = await model(fake)

        model.set(Self.mac) { $0.network = .threeG }

        #expect(model.options(of: Self.mac).network == .threeG)

        fake.refuses = true
        model.set(Self.mac) { $0.network = .offline }

        #expect(model.options(of: Self.mac).network == .threeG)
    }

    @Test func aDeviceOfTheNetworkIsRenamedAndForgotten() async {
        let fake = FakeDevices()
        fake.known = [DeviceInfo(address: "192.0.2.31", name: "iPhone, iOS 26", allowed: true)]
        let model = await model(fake)
        model.apply([request(from: "192.0.2.31")])

        await model.rename("192.0.2.31", to: "Test phone")

        #expect(model.devices.map(\.name) == ["Test phone"])

        await model.forget("192.0.2.31")

        #expect(model.devices.isEmpty)
        #expect(model.seen[Self.phone] == nil)
    }

    @Test func theTrafficOfADeviceIsFoundByTheNameOfItsRows() {
        let traffic = TrafficModel()
        traffic.name(address: "192.0.2.31", "Test phone")
        let phone = Device(key: Self.phone, name: "Test phone", kind: .other)

        #expect(traffic.name(of: phone) == "Test phone")
        #expect(traffic.name(of: DevicesModel.thisMac(port: 9090)) == "This Mac")
    }
}
