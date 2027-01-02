import SwiftUI

/// The message shown, or the one being written.
struct LivePanel: View {
    @Bindable var model: LiveModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if model.draft != nil {
                composer
            } else if let message = model.shown {
                shown(message)
            } else {
                Text("No message yet")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private var isOpen: Bool {
        model.current?.open == true
    }

    private func header(_ title: LocalizedStringKey, _ explanation: Text) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.headline)
            explanation.foregroundStyle(.secondary)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func buttons(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(spacing: 0) {
            Divider()
            HStack {
                Spacer()
                content()
            }
            .padding(12)
        }
    }

    @ViewBuilder private func shown(_ message: LiveItem) -> some View {
        let waits = message.held && isOpen
        header(title(of: message), explanation(of: message))
        Divider()
        if !message.isText {
            Text("Its bytes cannot be edited here. It goes on as it is.")
                .foregroundStyle(.secondary)
                .padding(14)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } else if waits {
            JSONEditor(text: $model.text, label: String(localized: "Held message"))
        } else {
            JSONViewer(text: model.text, label: String(localized: "Message"))
        }
        buttons {
            if waits {
                Button("Discard") { model.discard() }
                Button("Release to the App") { model.release() }
                    .buttonStyle(.borderedProminent)
            } else if message.isText {
                Button("Edit a Copy") { model.editCopy() }
                    .disabled(!isOpen)
                Button("Resend") { model.resend() }
                    .disabled(!isOpen)
            }
        }
    }

    private func title(of message: LiveItem) -> LocalizedStringKey {
        if message.held {
            return "Held message"
        }
        return message.simulated ? "Simulated message" : "Message"
    }

    private func explanation(of message: LiveItem) -> Text {
        if message.held {
            return isOpen
                ? Text("The app has not received it yet. Edit it if you like, then release it.")
                : Text("The connection closed before it was released.")
        }
        let time = message.time.formatted(.dateTime.hour().minute().second())
        return message.toApp ? Text("Delivered to the app at \(time)") : Text("Sent to the server at \(time)")
    }

    @ViewBuilder private var composer: some View {
        let events = model.current?.serverEvents == true
        let draft = Binding(get: { model.draft ?? LiveDraft() }, set: { model.draft = $0 })
        header("New message", Text("The app cannot tell it apart from a real message."))
        VStack(alignment: .leading, spacing: 10) {
            Picker("Destination", selection: draft.toApp) {
                Text("To the app").tag(true)
                if !events {
                    Text("To the server").tag(false)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            Picker("Repeat", selection: draft.every) {
                Text("Only once").tag(LiveRepeat.once)
                Text("Every 1 s").tag(LiveRepeat.everySecond)
                Text("Every 5 s").tag(LiveRepeat.everyFiveSeconds)
            }
        }
        .padding(.horizontal, 14)
        .padding(.bottom, 12)
        Divider()
        JSONEditor(text: draft.text, label: String(localized: "New message"))
        buttons {
            Button("Cancel") { model.draft = nil }
                .keyboardShortcut(.cancelAction)
            Button("Send") { model.send() }
                .buttonStyle(.borderedProminent)
                .disabled(!isOpen || draft.wrappedValue.text.isEmpty)
        }
    }
}
