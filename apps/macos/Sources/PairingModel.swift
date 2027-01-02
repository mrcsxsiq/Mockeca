import Observation

/// A device of the network that waits for the user to let it use the proxy.
struct AskingDevice: Identifiable, Equatable {
    let address: String
    var name: String

    var id: String { address }
}

/// What the app asks the engine about the devices of the network.
@MainActor
struct PairingActions {
    /// Says whether a device is being connected. Returns where devices reach the proxy.
    var connecting: (Bool) async -> NetworkAddress?
    /// Opens or closes the proxy for the network the Mac is on now.
    var follow: () async -> NetworkAddress?
    var decide: (_ address: String, _ allowed: Bool) async -> Bool
    var devices: () async -> [DeviceInfo]

    static let none = PairingActions(
        connecting: { _ in nil },
        follow: { nil },
        decide: { _, _ in false },
        devices: { [] }
    )
}

/// The devices of the network: where they reach the Mac, who waits and who is allowed.
@MainActor @Observable
final class PairingModel {
    var actions = PairingActions.none
    /// Whether the sheet that connects a device is on screen.
    var showing = false
    var tab = ConnectTab.iPhone
    private(set) var address: NetworkAddress?
    private(set) var asking: [AskingDevice] = []
    private(set) var allowed: [DeviceInfo] = []
    /// Counts the answers given, which change who is known.
    private(set) var decisions = 0
    /// Tells the table the name of a device.
    var named: (_ address: String, _ name: String) -> Void = { _, _ in }

    /// Reads who is allowed on this network.
    func load() async {
        allowed = await actions.devices().filter(\.allowed)
        for device in allowed {
            named(device.address, device.name)
        }
    }

    func opened() async {
        address = await actions.connecting(true)
        await load()
    }

    func closed() async {
        address = await actions.connecting(false)
    }

    func networkChanged() async {
        address = await actions.follow()
        await load()
    }

    /// A device tried to use the proxy. It says so again when more is known of it.
    func asks(_ address: String, name: String) {
        if let place = asking.firstIndex(where: { $0.address == address }) {
            asking[place].name = name
        } else {
            asking.append(AskingDevice(address: address, name: name))
        }
    }

    /// A device was let in without asking, as every one is.
    func joined() async {
        decisions += 1
        await load()
    }

    func answer(_ device: AskingDevice, allow: Bool) async {
        asking.removeAll { $0.address == device.address }
        if await actions.decide(device.address, allow) {
            decisions += 1
            await load()
        }
    }
}
