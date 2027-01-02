import SwiftUI

/// The Settings window (screens 26 to 30).
struct SettingsView: View {
    let capture: Capture

    var body: some View {
        TabView {
            Tab("Proxy", systemImage: "network") {
                ProxySettingsView(model: capture.settings)
            }
            Tab("Hosts", systemImage: "server.rack") {
                HostsSettingsView(
                    model: capture.hosts,
                    refusal: capture.traffic.refusal,
                    passThrough: { capture.passThrough(host: $0) }
                )
            }
            Tab("Security", systemImage: "lock.shield") {
                SecuritySettingsView(model: capture.security, projectOpen: capture.projectFolder != nil)
            }
            Tab("Command line", systemImage: "terminal") {
                CommandLineSettingsView(
                    model: capture.commandLine,
                    project: capture.projectFolder?.lastPathComponent,
                    scenarios: capture.summary.scenarios
                )
            }
        }
        .frame(width: 640)
    }
}

struct ProxySettingsView: View {
    private enum Field {
        case port, company
    }

    @Bindable var model: SettingsModel
    @FocusState private var focused: Field?

    var body: some View {
        Form {
            LabeledContent("Port") {
                HStack(spacing: 12) {
                    TextField(text: $model.typedPort) {
                        Text("Port")
                    }
                    .labelsHidden()
                    .monospacedDigit()
                    .frame(width: 78)
                    .focused($focused, equals: .port)
                    .onSubmit { commit(.port) }
                    Text(model.portProblem ?? String(localized: "Free"))
                        .foregroundStyle(model.portProblem == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
                }
            }
            LabeledContent("Protocols") {
                VStack(alignment: .leading) {
                    Toggle("HTTP/2", isOn: $model.http2)
                    Toggle("WebSocket and SSE in Live messages", isOn: $model.liveMessages)
                }
            }
            .padding(.top, 6)
            LabeledContent("When Mockeca opens") {
                opening
            }
            .padding(.top, 6)
            LabeledContent("Company proxy") {
                company
            }
            .padding(.top, 6)
            Picker("Keep in traffic", selection: $model.kept) {
                ForEach(SettingsModel.keptChoices, id: \.self) { count in
                    Text("\(count) requests").tag(count)
                }
            }
            .fixedSize()
            .padding(.top, 6)
        }
        .formStyle(.columns)
        .padding(24)
        // Leaving a field keeps what was typed in it, as Return does.
        .onChange(of: focused) { left, _ in
            if let left {
                commit(left)
            }
        }
    }

    private var opening: some View {
        VStack(alignment: .leading) {
            Toggle("Start capturing", isOn: $model.startsCapturing)
            Toggle("Turn on the macOS proxy", isOn: $model.turnsOnMacProxy)
            Toggle(
                "Open when I log in to this Mac",
                isOn: Binding(get: { model.opensAtLogin }, set: { model.openAtLogin($0) })
            )
            if let problem = model.loginProblem {
                note(problem).foregroundStyle(.red)
            }
            note(String(localized: "The macOS proxy goes back to normal when Mockeca quits, even if it crashes."))
        }
    }

    private var company: some View {
        VStack(alignment: .leading) {
            TextField(text: $model.typedCompany, prompt: Text(verbatim: "proxy.company.example:8080")) {
                Text("Company proxy")
            }
            .labelsHidden()
            .frame(width: 260)
            .focused($focused, equals: .company)
            .onSubmit { commit(.company) }
            if let problem = model.companyProblem {
                note(problem).foregroundStyle(.red)
            }
            note(String(localized: "Fill this in if your network only reaches the internet through a proxy."))
        }
    }

    private func note(_ text: String) -> some View {
        Text(text)
            .font(.callout)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func commit(_ field: Field) {
        switch field {
        case .port: Task { await model.commitPort() }
        case .company: model.commitCompany()
        }
    }
}
