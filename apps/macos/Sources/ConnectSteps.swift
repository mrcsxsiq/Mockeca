import SwiftUI

/// The kinds of device the sheet explains how to connect.
enum ConnectTab: CaseIterable, Identifiable {
    case iPhone
    case android
    case simulator
    case emulator

    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .iPhone: "iPhone"
        case .android: "Android"
        case .simulator: "iOS Simulator"
        case .emulator: "Android Emulator"
        }
    }

    /// Whether the device reaches the Mac over the network.
    var wireless: Bool { self == .iPhone || self == .android }

    /// Whether its apps refuse the certificate unless their debug build says otherwise.
    var needsTrustConfiguration: Bool { self == .android || self == .emulator }

    func steps(host: String, port: String) -> [ConnectStep] {
        switch self {
        case .iPhone: Self.iPhoneSteps(host: host, port: port)
        case .android: Self.androidSteps(host: host, port: port)
        case .simulator: Self.simulatorSteps
        case .emulator: Self.emulatorSteps(port: port)
        }
    }

    private static func iPhoneSteps(host: String, port: String) -> [ConnectStep] {
        [
            ConnectStep(
                title: "Join the same Wi-Fi as the Mac",
                detail: "The iPhone needs to reach \(host)."
            ),
            ConnectStep(title: "Set up the proxy", detail: """
            Settings, Wi-Fi, tap (i) next to the network, Configure Proxy, Manual. Server \(host), \
            port \(port). Then allow the iPhone here, when Mockeca asks.
            """),
            ConnectStep(
                title: "Install the certificate",
                detail: "Point the camera at the QR code and install the downloaded profile in Settings."
            ),
            ConnectStep(title: "Trust the certificate", detail: """
            Settings, General, About, Certificate Trust Settings. Turn on the Mockeca switch.
            """),
        ]
    }

    private static func androidSteps(host: String, port: String) -> [ConnectStep] {
        [
            ConnectStep(
                title: "Join the same Wi-Fi as the Mac",
                detail: "The phone needs to reach \(host)."
            ),
            ConnectStep(title: "Set up the proxy", detail: """
            Edit the Wi-Fi network and choose manual proxy. Host \(host), port \(port). Then allow the \
            phone here, when Mockeca asks.
            """),
            ConnectStep(title: "Install the certificate", detail: """
            Scan the QR code to download it, then search the settings for "CA certificate" and install it.
            """),
            ConnectStep(title: "Allow it in the debug build", detail: """
            The app only accepts user certificates if network_security_config allows it.
            """),
        ]
    }

    private static var simulatorSteps: [ConnectStep] {
        [
            ConnectStep(
                title: "Open the simulator",
                detail: "It uses the Mac network, with no proxy setup on the device."
            ),
            ConnectStep(title: "Prepare with one click", detail: """
            Mockeca installs the certificate in the open simulator and turns on the macOS proxy.
            """),
            ConnectStep(title: "Open the app", detail: "Requests show up in the main window."),
        ]
    }

    private static func emulatorSteps(port: String) -> [ConnectStep] {
        [
            ConnectStep(title: "Open the emulator", detail: "Mockeca finds the device through adb."),
            ConnectStep(
                title: "Prepare with one click",
                detail: "The proxy is set to 10.0.2.2, port \(port), and the certificate is copied."
            ),
            ConnectStep(title: "Allow it in the debug build", detail: """
            The app only accepts user certificates if network_security_config allows it.
            """),
        ]
    }
}

struct ConnectStep {
    let title: LocalizedStringKey
    let detail: LocalizedStringKey
}

/// What lets the debug build of an Android app accept a certificate that the user installed.
enum TrustConfiguration {
    static let xml = """
    <?xml version="1.0" encoding="utf-8"?>
    <!-- res/xml/network_security_config.xml, named in the manifest with
         android:networkSecurityConfig="@xml/network_security_config" -->
    <network-security-config>
        <debug-overrides>
            <trust-anchors>
                <certificates src="user" />
                <certificates src="system" />
            </trust-anchors>
        </debug-overrides>
    </network-security-config>

    """
}
