import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The Devices screen is laid out with devices of each kind, in each state.
@MainActor
struct DevicesViewTests {
    private func table(in view: NSView) -> NSTableView? {
        view as? NSTableView ?? view.subviews.lazy.compactMap { table(in: $0) }.first
    }

    /// The rows of the table on screen; none when the screen has no table.
    private func rows(of model: DevicesModel, paused: Bool = false) async throws -> Int? {
        let screen = DevicesView(
            model: model,
            scenarios: ["New user"],
            port: 9090,
            paused: paused,
            connect: {},
            viewTraffic: { _ in }
        )
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 720),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: screen)
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        let content = try #require(window.contentView)
        for _ in 0 ..< 100 where table(in: content)?.numberOfRows != model.devices.count {
            try await Task.sleep(for: .milliseconds(20))
        }
        window.layoutIfNeeded()
        return table(in: content)?.numberOfRows
    }

    private func request(from address: String?) -> TrafficEvent {
        .request(
            id: 1,
            method: "GET",
            scheme: "https",
            host: "api.example.com",
            port: nil,
            target: "/",
            via: 9090,
            from: address,
            at: Date(timeIntervalSince1970: 0)
        )
    }

    private func refusal(from address: String?, via port: UInt16 = 9090) -> TrafficEvent {
        .refused(host: "api.example.com", from: address, via: port, trusted: false)
    }

    @Test func withNoDeviceThereIsNoTable() async throws {
        #expect(try await rows(of: DevicesModel()) == nil)
    }

    @Test func eachDeviceHasARowAndItsDetails() async throws {
        let model = DevicesModel()
        model.actions.known = {
            [
                DeviceInfo(address: "192.0.2.31", name: "iPhone, iOS 26", allowed: true),
                DeviceInfo(address: "192.0.2.44", name: "Test phone", allowed: true),
                DeviceInfo(address: "192.0.2.52", name: "Android device", allowed: false),
            ]
        }
        model.listening(on: 9090)
        model.connected(port: 9091, name: "Pixel 8")
        await model.load()
        model.apply([request(from: nil), request(from: "192.0.2.31")])

        // Read, with nothing read yet and not allowed: each is selected in turn.
        for device in model.devices {
            model.selected = device.key
            #expect(try await rows(of: model) == 5)
        }

        // Refused, which each kind of device is helped with in its own way.
        model.apply([
            refusal(from: "192.0.2.31"),
            refusal(from: "192.0.2.44"),
            refusal(from: nil, via: 9091),
            refusal(from: nil),
        ])
        for device in model.devices where device.allowed {
            model.selected = device.key
            #expect(try await rows(of: model, paused: device.address == nil) == 5)
        }
    }
}
