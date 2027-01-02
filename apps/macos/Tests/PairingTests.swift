import AppKit
import CoreImage
@testable import Mockeca
import SwiftUI
import Testing

@MainActor
struct PairingTests {
    private final class Fake {
        var connecting: [Bool] = []
        var decided: [String: Bool] = [:]
        var devices: [DeviceInfo] = []
        var address: NetworkAddress? = NetworkAddress(host: "192.0.2.14", port: 9090)

        @MainActor var actions: PairingActions {
            PairingActions(
                connecting: { connecting in
                    self.connecting.append(connecting)
                    return connecting ? self.address : nil
                },
                follow: { self.address },
                decide: { address, allowed in
                    self.decided[address] = allowed
                    self.devices.append(DeviceInfo(address: address, name: "iPhone, iOS 26", allowed: allowed))
                    return true
                },
                devices: { self.devices }
            )
        }
    }

    private let fake = Fake()

    private func model() -> PairingModel {
        let model = PairingModel()
        model.actions = fake.actions
        return model
    }

    @Test func theProxyIsOpenWhileTheSheetIs() async {
        let model = model()

        await model.opened()
        #expect(model.address?.host == "192.0.2.14")
        await model.closed()
        #expect(model.address == nil)
        #expect(fake.connecting == [true, false])

        await model.networkChanged()
        #expect(model.address == fake.address)
    }

    @Test func aDeviceThatJoinsByItselfIsReadWithTheOthers() async {
        let model = model()
        fake.devices = [DeviceInfo(address: "192.0.2.52", name: "iPhone, iOS 26", allowed: true)]

        await model.joined()

        #expect(model.allowed.map(\.address) == ["192.0.2.52"])
        #expect(model.asking.isEmpty)
        #expect(model.decisions == 1)
    }

    @Test func aDeviceWaitsForAnAnswer() async throws {
        let model = model()
        var named: [String: String] = [:]
        model.named = { named[$0] = $1 }

        model.asks("192.0.2.52", name: "Device")
        model.asks("192.0.2.52", name: "iPhone, iOS 26")
        model.asks("192.0.2.53", name: "Android device")
        #expect(model.asking.map(\.name) == ["iPhone, iOS 26", "Android device"])

        try await model.answer(#require(model.asking.first), allow: true)
        try await model.answer(#require(model.asking.first), allow: false)

        #expect(model.asking.isEmpty)
        #expect(fake.decided == ["192.0.2.52": true, "192.0.2.53": false])
        #expect(model.allowed.map(\.address) == ["192.0.2.52"])
        #expect(named == ["192.0.2.52": "iPhone, iOS 26"])
    }

    @Test func rowsOfADeviceTakeItsName() {
        let traffic = TrafficModel()
        traffic.apply([.request(
            id: 1, method: "GET", scheme: "https", host: "api.example.com", port: nil,
            target: "/v1/orders", via: 9090, from: "192.0.2.52", at: .now
        )])
        #expect(traffic.rows.first?.device == "192.0.2.52")

        traffic.name(address: "192.0.2.52", "iPhone, iOS 26")
        traffic.apply([.deviceAsks(address: "192.0.2.53", name: "Device")])

        #expect(traffic.rows.map(\.device) == ["iPhone, iOS 26"])
    }

    @Test func theStepsSayWhereTheProxyIs() {
        for tab in ConnectTab.allCases {
            #expect(tab.steps(host: "192.0.2.14", port: "9090").count >= 3)
        }
        #expect(ConnectTab.allCases.filter(\.wireless) == [.iPhone, .android])
        #expect(ConnectTab.allCases.filter(\.needsTrustConfiguration) == [.android, .emulator])
    }

    @Test func theTrustConfigurationIsXMLForDebugBuildsOnly() throws {
        let document = try XMLDocument(xmlString: TrustConfiguration.xml)

        #expect(document.rootElement()?.name == "network-security-config")
        #expect(try document.nodes(forXPath: "//debug-overrides//certificates[@src='user']").count == 1)
        #expect(try document.nodes(forXPath: "//base-config | //domain-config").isEmpty)
    }

    @Test func aCameraReadsTheAddressInTheCode() throws {
        let page = "http://192.0.2.14:9090/cert"
        let code = try CIImage(cgImage: #require(QRCode.image(of: page)))
        // The white margin of the view, which readers look for.
        let margin = CIImage(color: .white).cropped(to: code.extent.insetBy(dx: -48, dy: -48))

        let reader = try #require(CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: nil))
        let found = reader.features(in: code.composited(over: margin)).compactMap { $0 as? CIQRCodeFeature }

        #expect(found.map(\.messageString) == [page])
    }

    @Test func theSheetIsDrawn() async throws {
        let capture = Capture()
        capture.pairing.actions = fake.actions
        for tab in ConnectTab.allCases {
            capture.pairing.tab = tab
            try await draw(ConnectSheet(capture: capture))
        }
        capture.pairing.tab = .iPhone
        capture.pairing.asks("192.0.2.52", name: "iPhone, iOS 26")
        try await draw(ConnectSheet(capture: capture))

        await capture.pairing.answer(AskingDevice(address: "192.0.2.52", name: ""), allow: true)
        capture.traffic.apply([.request(
            id: 1, method: "GET", scheme: "https", host: "api.example.com", port: nil,
            target: "/", via: 9090, from: "192.0.2.52", at: .now
        )])
        try await draw(ConnectSheet(capture: capture))
        fake.address = nil
        try await draw(ConnectSheet(capture: capture))
        capture.problem = "no iOS simulator is booted"
        try await draw(ConnectSheet(capture: capture))
    }

    @Test func withNoEngineNothingIsAsked() async {
        let capture = Capture()
        let actions = capture.pairingActions

        #expect(await actions.connecting(true) == nil)
        #expect(await actions.follow() == nil)
        #expect(await actions.decide("192.0.2.52", true) == false)
        #expect(await actions.devices().isEmpty)
    }

    private func draw(_ view: some View) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 680, height: 560),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view)
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(200))
    }
}
