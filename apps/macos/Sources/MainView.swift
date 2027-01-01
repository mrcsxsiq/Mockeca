import SwiftUI

struct MainView: View {
    @Bindable var capture: Capture

    var body: some View {
        NavigationSplitView {
            Sidebar(capture: capture)
                .navigationSplitViewColumnWidth(min: 190, ideal: 208, max: 280)
        } detail: {
            VStack(spacing: 0) {
                traffic.frame(maxWidth: .infinity, maxHeight: .infinity)
                Divider()
                StatusBar(capture: capture)
            }
            .navigationTitle("Traffic")
            .navigationSubtitle(titled(subtitle))
            .toolbar { MainToolbar(capture: capture) }
        }
        .frame(minWidth: 960, minHeight: 560)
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

    @ViewBuilder private var traffic: some View {
        if capture.traffic.rows.isEmpty {
            ContentUnavailableView {
                VStack(spacing: 12) {
                    Image(.bowl)
                        .resizable()
                        .frame(width: 64, height: 64)
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    Text("Waiting for the first request")
                }
            } description: {
                Text("Connect a simulator or an emulator, then open your app.")
            } actions: {
                ConnectMenu(capture: capture)
                    .menuStyle(.button)
                    .buttonStyle(.borderedProminent)
                    .fixedSize()
            }
        } else {
            TrafficTable(capture: capture)
        }
    }

    private func titled(_ state: Text) -> Text {
        guard let project = capture.project else { return state }
        return Text("\(state) · \(Text(verbatim: project))")
    }

    private var subtitle: Text {
        guard let port = capture.listeningPort else { return Text("Not listening") }
        if capture.paused {
            return Text("Capture paused, traffic passes through")
        }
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

/// How many requests there are and how much of the project answers them.
private struct StatusBar: View {
    let capture: Capture

    var body: some View {
        HStack {
            requests
            Spacer()
            if capture.project != nil {
                if capture.mocksActive {
                    Text("^[\(Int(capture.summary.mocked)) mocked endpoint](inflect: true)")
                } else {
                    Text("Mocks off")
                }
            }
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 16)
        .frame(height: 28)
    }

    private var requests: Text {
        let count = capture.traffic.requestCount
        return count == 0 ? Text("No requests") : Text("^[\(count) request](inflect: true)")
    }
}
