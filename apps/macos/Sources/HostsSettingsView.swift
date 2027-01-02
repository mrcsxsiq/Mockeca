import SwiftUI

/// The Hosts tab of the Settings window (screen 27).
struct HostsSettingsView: View {
    @Bindable var model: HostsModel
    /// The latest host that refused the certificate and is still read.
    let refusal: Refusal?
    let passThrough: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("""
            Choose what to do with each server. Those that reject the Mockeca certificate need to pass through, \
            or the app loses the connection.
            """)
            .fixedSize(horizontal: false, vertical: true)
            if let refusal {
                banner(refusal)
            }
            list
            HStack {
                TextField(text: $model.typed, prompt: Text(verbatim: "*.yourservice.example")) {
                    Text("Host")
                }
                .labelsHidden()
                .frame(width: 260)
                .onSubmit { model.add() }
                Button("Add host") { model.add() }
            }
            if let problem = model.problem {
                Text(problem)
                    .font(.callout)
                    .foregroundStyle(.red)
            }
        }
        .padding(24)
        .onAppear { model.reload() }
    }

    private func banner(_ refusal: Refusal) -> some View {
        let time = refusal.time.formatted(date: .omitted, time: .shortened)
        let host = Text(verbatim: refusal.host).bold().foregroundStyle(Color(.simulated))
        return HStack {
            Text("\(host) rejected the certificate at \(time)")
            Spacer()
            Button("Pass through") { passThrough(refusal.host) }
        }
        .padding(10)
        .background(Color(.simulatedBackground), in: RoundedRectangle(cornerRadius: 8))
    }

    private var list: some View {
        ScrollView {
            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 8) {
                GridRow {
                    Text("Host")
                    Text("What to do")
                    Text("Reason")
                    Color.clear.gridCellUnsizedAxes([.horizontal, .vertical])
                }
                .font(.callout)
                .foregroundStyle(.secondary)
                Divider()
                ForEach(model.hosts, id: \.pattern) { host in
                    row(host)
                }
            }
        }
        .frame(height: 220)
    }

    private func row(_ host: ListedHost) -> some View {
        GridRow {
            Text(host.pattern)
                .font(.body.monospaced())
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: .infinity, alignment: .leading)
                .help(host.pattern)
            Picker("What to do", selection: Binding(get: { host.choice }, set: { model.choose($0, for: host) })) {
                Text("Read").tag(HostChoice.read)
                Text("Pass through").tag(HostChoice.passThrough)
                Text("Block").tag(HostChoice.block)
            }
            .labelsHidden()
            .frame(width: 140)
            reason(host.origin)
                .foregroundStyle(.secondary)
            Button("Remove \(host.pattern)", systemImage: "xmark") { model.remove(host) }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
        }
    }

    private func reason(_ origin: HostOrigin) -> Text {
        switch origin {
        case .project: Text("Project host")
        case .default: Text("Mockeca default")
        case .user: Text("Added by you")
        }
    }
}
