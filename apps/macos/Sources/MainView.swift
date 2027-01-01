import SwiftUI

struct MainView: View {
    @Bindable var capture: Capture

    var body: some View {
        Group {
            if capture.traffic.rows.isEmpty {
                ContentUnavailableView {
                    Label("Waiting for the first request", systemImage: "arrow.left.arrow.right")
                } description: {
                    Text("Connect a simulator or an emulator, then open your app.")
                } actions: {
                    ConnectMenu(capture: capture).fixedSize()
                }
            } else {
                TrafficTable(capture: capture)
            }
        }
        .frame(minWidth: 720, minHeight: 480)
        .navigationTitle("Traffic")
        .navigationSubtitle(titled(subtitle))
        .toolbar {
            Button("Clear", systemImage: "trash") { capture.traffic.clear() }
                .keyboardShortcut("k")
                .disabled(capture.traffic.rows.isEmpty)
            ConnectMenu(capture: capture)
        }
        .sheet(item: .constant(capture.traffic.held.first)) { held in
            HeldRequestView(capture: capture, held: held, waiting: capture.traffic.held.count - 1)
                // A request can be held twice: before the server and with its answer.
                .id("\(held.id) \(held.atResponse)")
        }
        .alert("Something went wrong", isPresented: shows(\.problem), presenting: capture.problem) { _ in
            Button("OK") {}
        } message: { problem in
            Text(problem)
        }
        .alert("Device connected", isPresented: shows(\.notice), presenting: capture.notice) { _ in
            Button("OK") {}
        } message: { notice in
            Text(notice)
        }
    }

    private func titled(_ state: Text) -> Text {
        guard let project = capture.project else { return state }
        return Text("\(state) · \(Text(verbatim: project))")
    }

    private var subtitle: Text {
        guard let port = capture.listeningPort else { return Text("Not listening") }
        let address = "127.0.0.1:\(port)"
        if capture.devices.isEmpty {
            return Text("Listening on \(address)")
        }
        return Text("Listening on \(address), ^[\(capture.devices.count) device](inflect: true)")
    }

    private func shows(_ message: ReferenceWritableKeyPath<Capture, String?>) -> Binding<Bool> {
        Binding(
            get: { capture[keyPath: message] != nil },
            set: { if !$0 { capture[keyPath: message] = nil } }
        )
    }
}

private struct ConnectMenu: View {
    let capture: Capture

    var body: some View {
        Menu {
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
        } label: {
            Label("Connect device", systemImage: "iphone")
        }
        .disabled(capture.listeningPort == nil || capture.connecting)
    }
}
