import Foundation
import Observation

/// What the Devices screen asks the engine.
@MainActor
struct DeviceActions {
    var known: () async -> [DeviceInfo]
    var options: (DeviceKey) -> DeviceOptions
    var set: (DeviceKey, DeviceOptions) -> Bool
    var rename: (_ address: String, _ name: String) async -> Bool
    var forget: (_ address: String) async -> Bool
    var allow: (_ address: String, _ allowed: Bool) async -> Bool

    static let none = DeviceActions(
        known: { [] },
        options: { _ in .initial },
        set: { _, _ in false },
        rename: { _, _ in false },
        forget: { _ in false },
        allow: { _, _ in false }
    )
}

/// What a device is, as far as it says.
enum DeviceKind: Equatable {
    case iPhone, android, thisMac, other

    init(named name: String) {
        if name.contains("iPhone") || name.contains("iPad") {
            self = .iPhone
        } else if name.contains("Android") {
            self = .android
        } else {
            self = .other
        }
    }
}

/// One row of the Devices screen.
struct Device: Identifiable, Equatable {
    let key: DeviceKey
    var name: String
    var kind: DeviceKind
    /// False for a device of the network that the user did not let in.
    var allowed = true

    var id: DeviceKey { key }

    /// What the row says under the name.
    var subtitle: String {
        switch kind {
        case .iPhone: String(localized: "iOS, Wi-Fi")
        case .android where address == nil: String(localized: "Android emulator")
        case .android: String(localized: "Android, Wi-Fi")
        case .thisMac: String(localized: "iOS Simulator and apps of this Mac")
        case .other: String(localized: "Local network")
        }
    }

    /// The address of a device of the network.
    var address: String? {
        if case let .network(address) = key {
            return address
        }
        return nil
    }
}

/// What was seen of the traffic of a device.
struct DeviceSeen: Equatable {
    var requests = 0
    var last: Date?
    /// A request over TLS was read, so the device trusts the certificate.
    var readHTTPS = false
    /// An app of it did not accept the certificate, and nothing was read since.
    var rejected = false
}

/// The devices that use the proxy, what each one sent and what the user chose for it.
@MainActor @Observable
final class DevicesModel {
    var actions = DeviceActions.none
    var selected: DeviceKey?
    private(set) var seen: [DeviceKey: DeviceSeen] = [:]
    private var known: [DeviceInfo] = []
    /// The emulators connected, and the simulators, which arrive where this Mac does.
    private var connected: [Device] = []
    /// What was chosen, as the engine last said.
    private var chosen: [DeviceKey: DeviceOptions] = [:]
    /// The port of this Mac that is not that of an emulator.
    private var mainPort: UInt16?

    var devices: [Device] {
        var devices = connected
        if let mainPort, seen[.local(port: mainPort)] != nil,
           !devices.contains(where: { $0.key == .local(port: mainPort) })
        {
            devices.insert(Self.thisMac(port: mainPort), at: 0)
        }
        devices += known.map { device in
            Device(
                key: .network(address: device.address),
                name: device.name,
                kind: DeviceKind(named: device.name),
                allowed: device.allowed
            )
        }
        return devices
    }

    /// The device of the row the user picked, or the first one.
    var current: Device? {
        devices.first { $0.key == selected } ?? devices.first
    }

    static func thisMac(port: UInt16) -> Device {
        Device(key: .local(port: port), name: String(localized: "This Mac"), kind: .thisMac)
    }

    func listening(on port: UInt16) {
        mainPort = port
    }

    /// A device of this Mac that was connected.
    func connected(port: UInt16, name: String) {
        let key = DeviceKey.local(port: port)
        let device = port == mainPort ? Self.thisMac(port: port) : Device(key: key, name: name, kind: .android)
        connected.removeAll { $0.key == key }
        connected.append(device)
    }

    func disconnected() {
        connected = []
    }

    func apply(_ batch: [TrafficEvent]) {
        for event in batch {
            switch event {
            case let .request(_, _, scheme, _, _, _, via, from, time):
                let key = Self.key(from: from, via: via)
                var device = seen[key] ?? DeviceSeen()
                device.requests += 1
                device.last = time
                if scheme == "https" {
                    device.readHTTPS = true
                    device.rejected = false
                }
                seen[key] = device
            // A device that accepted the certificate before only has an app that pins.
            case let .refused(_, from, via, trusted) where !trusted:
                seen[Self.key(from: from, via: via), default: DeviceSeen()].rejected = true
            default:
                break
            }
        }
    }

    /// The table was emptied: the counts start again.
    func cleared() {
        for key in seen.keys {
            seen[key]?.requests = 0
        }
    }

    /// Reads who the user decided about, and what the engine holds for each device.
    func load() async {
        known = await actions.known()
        refresh()
    }

    /// The engine forgets or renames scenarios with the project, so what was chosen is read again.
    func refresh() {
        chosen = Dictionary(uniqueKeysWithValues: devices.map { ($0.key, actions.options($0.key)) })
    }

    func options(of key: DeviceKey) -> DeviceOptions {
        chosen[key] ?? actions.options(key)
    }

    func set(_ key: DeviceKey, _ change: (inout DeviceOptions) -> Void) {
        var options = options(of: key)
        change(&options)
        if actions.set(key, options) {
            chosen[key] = options
        }
    }

    /// The next request says again whether the certificate is accepted.
    func testAgain(_ key: DeviceKey) {
        seen[key]?.rejected = false
    }

    func rename(_ address: String, to name: String) async {
        if await actions.rename(address, name) {
            await load()
        }
    }

    /// The device is asked about again the next time it tries.
    func forget(_ address: String) async {
        if await actions.forget(address) {
            seen[.network(address: address)] = nil
            await load()
        }
    }

    func allow(_ address: String) async {
        if await actions.allow(address, true) {
            await load()
        }
    }

    private static func key(from address: String?, via port: UInt16) -> DeviceKey {
        if let address {
            .network(address: address)
        } else {
            .local(port: port)
        }
    }
}

extension DeviceOptions {
    /// What a device has before anything is chosen for it.
    static let initial = DeviceOptions(scenario: nil, network: .normal, captured: true, onlyListedHosts: false)
}

extension DeviceNetwork {
    static let all: [DeviceNetwork] = [.normal, .fourG, .threeG, .unstable, .offline]

    var title: String {
        switch self {
        case .normal: String(localized: "Normal")
        case .fourG: "4G"
        case .threeG: "3G"
        case .unstable: String(localized: "Unstable")
        case .offline: String(localized: "No internet")
        }
    }
}
