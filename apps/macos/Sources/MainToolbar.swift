import SwiftUI

struct MainToolbar: ToolbarContent {
    let capture: Capture
    let view: TrafficViewState

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            Button(
                capture.paused ? "Resume Capture" : "Pause Capture",
                systemImage: capture.paused ? "play.fill" : "pause.fill"
            ) {
                capture.setPaused(!capture.paused)
            }
            .disabled(capture.listeningPort == nil)
            Button("Clear", systemImage: "trash") { capture.traffic.clear() }
                .disabled(capture.traffic.rows.isEmpty)
            BreakpointsButton(capture: capture)
            ColumnsButton(state: view)
            ConnectMenu(capture: capture)
        }
        ToolbarItemGroup(placement: .primaryAction) {
            DevicePicker(capture: capture, view: view)
            ScenarioPicker(capture: capture)
            Toggle("Mocks active", isOn: Binding(get: { capture.mocksActive }, set: { capture.setMocksActive($0) }))
                .toggleStyle(.checkbox)
                .help("With the mocks off, everything goes to the server")
        }
    }
}

/// Shows the requests of one device, or of all.
struct DevicePicker: View {
    let capture: Capture
    let view: TrafficViewState

    var body: some View {
        Picker("Device", selection: Binding(get: { view.device }, set: { view.device = $0 })) {
            Text("All devices").tag(String?.none)
            ForEach(names, id: \.self) { name in
                Text(verbatim: name).tag(String?.some(name))
            }
        }
        .help("Show the requests of one device")
    }

    /// Those with requests in the table, and the chosen one even once its requests are gone.
    private var names: [String] {
        var names = capture.traffic.devices
        if let chosen = view.device {
            names.insert(chosen)
        }
        return names.sorted()
    }
}

struct ScenarioPicker: View {
    let capture: Capture

    var body: some View {
        Picker("Scenario", selection: Binding(get: { capture.scenario }, set: { capture.choose(scenario: $0) })) {
            Text("No scenario").tag(String?.none)
            ForEach(capture.summary.scenarios, id: \.self) { name in
                Text(verbatim: name).tag(String?.some(name))
            }
        }
        .disabled(capture.summary.scenarios.isEmpty)
    }
}

struct ConnectMenu: View {
    let capture: Capture

    var body: some View {
        Menu {
            ConnectButtons(capture: capture)
        } label: {
            Label("Connect device", systemImage: "iphone")
        }
        .disabled(capture.listeningPort == nil || capture.connecting)
    }
}

struct ConnectButtons: View {
    let capture: Capture

    var body: some View {
        Button("Android Emulator") { capture.connectEmulators() }
        Button {
            capture.connectSimulators()
        } label: {
            Text("iOS Simulator")
            Text("Sets the proxy of this Mac while connected")
        }
        Divider()
        Button("Disconnect All") { capture.disconnect() }
            .disabled(capture.devices.isEmpty)
    }
}
