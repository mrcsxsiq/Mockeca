import SwiftUI

/// The parts of the app, in the order of the sidebar.
enum Page: CaseIterable, Identifiable {
    case traffic, liveMessages, endpoints, rules, scenarios, devices, log, settings

    var id: Self {
        self
    }

    var title: LocalizedStringKey {
        switch self {
        case .traffic: "Traffic"
        case .liveMessages: "Live messages"
        case .endpoints: "Saved endpoints"
        case .rules: "Rules"
        case .scenarios: "Scenarios"
        case .devices: "Devices"
        case .log: "Log"
        case .settings: "Settings"
        }
    }

    var symbol: String {
        switch self {
        case .traffic: "arrow.left.arrow.right"
        case .liveMessages: "waveform.path.ecg"
        case .endpoints: "bookmark"
        case .rules: "arrow.triangle.branch"
        case .scenarios: "square.3.layers.3d"
        case .devices: "iphone"
        case .log: "terminal"
        case .settings: "slider.horizontal.3"
        }
    }

    /// Whether it has a screen. The others show what is coming.
    var ready: Bool {
        switch self {
        case .traffic, .endpoints, .rules, .scenarios, .devices: true
        case .liveMessages, .log, .settings: false
        }
    }
}
