import SwiftUI

/// WebSocket and SSE messages, one by one, with what can be done to each (screen 24).
struct LiveView: View {
    @Bindable var model: LiveModel

    var body: some View {
        if model.connections.isEmpty {
            ContentUnavailableView(
                "No live connection",
                systemImage: "waveform.path.ecg",
                description: Text("WebSocket and SSE connections of the hosts you read appear here.")
            )
        } else {
            HStack(spacing: 0) {
                connections.frame(width: 210)
                Divider()
                VStack(spacing: 0) {
                    messages
                    Divider()
                    footer
                }
                .frame(minWidth: 280, maxWidth: .infinity)
                Divider()
                LivePanel(model: model).frame(width: 320)
            }
        }
    }

    private var connections: some View {
        List(selection: $model.selected) {
            Section("Connections") {
                ForEach(model.connections) { connection in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: connection.path).fontWeight(.medium).lineLimit(2)
                        Text(description(of: connection)).font(.caption).foregroundStyle(.secondary)
                    }
                    .help(connection.host + connection.path)
                    .tag(connection.id)
                }
            }
        }
    }

    private func description(of connection: LiveConnection) -> LocalizedStringKey {
        let count = connection.messages.count
        return switch (connection.serverEvents, connection.open) {
        case (false, true): "WebSocket, open, ^[\(count) message](inflect: true)"
        case (false, false): "WebSocket, closed, ^[\(count) message](inflect: true)"
        case (true, true): "SSE, open, ^[\(count) message](inflect: true)"
        case (true, false): "SSE, closed, ^[\(count) message](inflect: true)"
        }
    }

    private var messages: some View {
        Table(model.current?.messages ?? [], selection: $model.selectedMessage) {
            TableColumn("Time") { message in
                Text(message.time, format: .dateTime.hour().minute().second()).foregroundStyle(.secondary)
            }
            .width(70)
            TableColumn("Direction") { message in
                Label(
                    message.toApp ? "To the app" : "From the app",
                    systemImage: message.toApp ? "arrow.down" : "arrow.up"
                )
                .foregroundStyle(message.toApp ? AnyShapeStyle(.primary) : AnyShapeStyle(.tint))
            }
            .width(110)
            TableColumn("Message") { message in
                HStack {
                    Text(verbatim: line(of: message))
                        .monospaced()
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if let tag = tag(of: message) {
                        Text(tag)
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.orange)
                    }
                }
            }
            TableColumn("Size") { message in
                Text(Int64(message.size), format: .byteCount(style: .file)).foregroundStyle(.secondary)
            }
            .width(60)
        }
    }

    private func line(of message: LiveItem) -> String {
        guard message.isText else { return String(localized: "Binary message") }
        let text = model.current?.serverEvents == true ? LiveModel.data(ofEvent: message.preview) : message.preview
        return text.replacing("\n", with: " ")
    }

    private func tag(of message: LiveItem) -> LocalizedStringKey? {
        if message.held {
            return model.current?.open == true ? "Held" : "Not delivered"
        }
        return message.simulated ? "Simulated" : nil
    }

    private var footer: some View {
        HStack(spacing: 10) {
            Text("^[\(model.current?.messages.count ?? 0) message](inflect: true)")
            Spacer()
            if model.repeating != nil {
                Text("Sending again and again")
                Button("Stop") { model.stopRepeating() }
                    .controlSize(.small)
            }
            Text(state)
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 12)
        .frame(height: 28)
    }

    private var state: LocalizedStringKey {
        if model.current?.open != true {
            return "Connection closed"
        }
        return model.holding ? "New server messages are held" : "Messages pass straight through"
    }
}

/// Holding, cutting and writing, in the toolbar of the window.
struct LiveToolbar: View {
    @Bindable var model: LiveModel

    var body: some View {
        Toggle("Hold server messages", isOn: $model.holding)
            .toggleStyle(.checkbox)
        Button("Drop Connection") { model.drop() }
            .disabled(model.current?.open != true)
        Button("New Message") { model.compose() }
            .disabled(model.current?.open != true)
    }
}
