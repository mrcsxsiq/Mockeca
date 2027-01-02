import SwiftUI

/// What can be switched from the menu bar, with no window (screen 39).
struct MenuBarPanel: View {
    let capture: Capture
    let model: PanelModel
    /// Shows the window, and puts the panel away.
    let openWindow: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            waiting
            scenario
            Divider()
            endpoints
                .opacity(capture.mocksActive ? 1 : 0.55)
            Divider()
            unmatched
            Divider()
            footer
        }
        .frame(width: 340)
        .task(id: capture.revision) { await model.load(recent: capture.recentRequests) }
    }

    private var header: some View {
        HStack(spacing: 9) {
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .frame(width: 34, height: 34)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: "Mockeca").font(.headline)
                Group {
                    if let port = capture.listeningPort {
                        Text(verbatim: "127.0.0.1:\(port)")
                    } else {
                        Text("Not listening")
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            Spacer()
            Toggle("Mocks active", isOn: Binding(
                get: { capture.mocksActive },
                set: { capture.setMocksActive($0) }
            ))
            .toggleStyle(.checkbox)
        }
        .padding(16)
    }

    /// What cannot wait: a stopped request, or a capture that is paused.
    @ViewBuilder private var waiting: some View {
        let stopped = capture.traffic.held.count { !$0.gaveUp }
        if stopped > 0 {
            Button(action: openWindow) {
                Text("^[\(stopped) request](inflect: true) stopped")
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.blue)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            Divider()
        }
        if capture.paused {
            HStack {
                Text("Capture paused, traffic passes through")
                Spacer()
                Button("Resume") { capture.setPaused(false) }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            Divider()
        }
    }

    private var scenario: some View {
        HStack {
            Text("Scenario").fontWeight(.semibold)
            Spacer()
            Picker("Scenario", selection: Binding(
                get: { capture.scenario },
                set: { capture.choose(scenario: $0) }
            )) {
                Text("No scenario").tag(String?.none)
                ForEach(capture.summary.scenarios, id: \.self) { name in
                    Text(verbatim: name).tag(String?.some(name))
                }
            }
            .labelsHidden()
            .frame(width: 190, alignment: .trailing)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    private var endpoints: some View {
        VStack(alignment: .leading, spacing: 12) {
            if model.endpoints.isEmpty {
                Text(capture
                    .project == nil ? "No project open" : "Endpoints that are mocked or were just called show here.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            ForEach(model.endpoints) { endpoint in
                row(endpoint)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    private func row(_ endpoint: EndpointInfo) -> some View {
        let current = model.answer(of: endpoint, scenario: capture.scenario)
        let changed = current != .real && current != .unmatched
        return VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: endpoint.title)
                .fontWeight(.medium)
                .lineLimit(1)
                .truncationMode(.middle)
            Picker(endpoint.title, selection: Binding(
                get: { current },
                set: { answer in Task { await model.actions.answer(endpoint.id, answer) } }
            )) {
                ForEach(model.options(
                    for: endpoint,
                    current: current,
                    unmatched: capture.summary.unmatched
                )) { option in
                    Text(verbatim: option.title).tag(option.answer)
                }
            }
            .labelsHidden()
            .padding(2)
            .background(changed ? Color.orange.opacity(0.15) : .clear, in: RoundedRectangle(cornerRadius: 7))
        }
    }

    private var unmatched: some View {
        var status = UnmatchedChoice.defaultStatus
        if case let .error(current) = capture.summary.unmatched {
            status = current
        }
        return HStack {
            Text("Unmatched requests")
            Spacer()
            Picker("Unmatched requests", selection: Binding(
                get: { UnmatchedChoice(capture.summary.unmatched) },
                set: { capture.setUnmatched($0.policy(status: status)) }
            )) {
                ForEach(UnmatchedChoice.allCases) { choice in
                    Text(choice.title).tag(choice)
                }
            }
            .labelsHidden()
            .fixedSize()
        }
        // While a scenario is on, its own policy is the one in force.
        .disabled(capture.scenario != nil || capture.listeningPort == nil)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
    }

    private var footer: some View {
        VStack(spacing: 0) {
            Button(action: openWindow) {
                HStack {
                    Text("Open window")
                    Spacer()
                    Text(verbatim: "⌘O").foregroundStyle(.secondary)
                }
                .contentShape(Rectangle())
            }
            .keyboardShortcut("o")
            .padding(.vertical, 5)
            Button {
                capture.sendEverythingToServer()
            } label: {
                Text("Send everything back to the real server")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .padding(.vertical, 5)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }
}
