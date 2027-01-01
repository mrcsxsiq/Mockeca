import SwiftUI

/// The method, the path, the body and the headers of a held request.
struct RequestPane: View {
    let model: PopupModel

    @State private var headers = false

    private static let methods = ["GET", "POST", "PUT", "PATCH", "DELETE"]

    var body: some View {
        if let draft = model.request {
            VStack(spacing: 10) {
                HStack(spacing: 6) {
                    Picker("Method", selection: field(\.method, of: draft)) {
                        ForEach(methods(with: draft.method), id: \.self) { Text(verbatim: $0).tag($0) }
                    }
                    .labelsHidden()
                    .fixedSize()
                    TextField("Path", text: field(\.target, of: draft))
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .monospaced()
                }
                EditorCard(headers: $headers) {
                    if headers {
                        HeadersEditor(headers: field(\.headers, of: draft))
                    } else if draft.fixedBody != nil {
                        Text("The body is not text or is too large to show. It goes as it is.")
                            .foregroundStyle(.secondary)
                            .padding(12)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    } else {
                        JSONEditor(text: field(\.body, of: draft), label: String(localized: "Request body"))
                    }
                }
            }
            // A request with no body opens on what it has.
            .onAppear { headers = draft.body.isEmpty && draft.fixedBody == nil }
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func methods(with method: String) -> [String] {
        Self.methods.contains(method) ? Self.methods : [method] + Self.methods
    }

    private func field<Value>(_ path: WritableKeyPath<RequestDraft, Value>, of draft: RequestDraft) -> Binding<Value> {
        Binding(
            get: { (model.request ?? draft)[keyPath: path] },
            set: { model.request?[keyPath: path] = $0 }
        )
    }
}

/// A response being edited before it is returned.
struct ResponsePane: View {
    let model: PopupModel

    @State private var headers = false

    private static let codes = ["200", "400", "401", "404", "500"]

    var body: some View {
        if let draft = model.response {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 6) {
                    Button {
                        model.back()
                    } label: {
                        Label("Back", systemImage: "chevron.left")
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .help("Back")
                    Group {
                        if let name = draft.name {
                            Text(verbatim: name)
                        } else {
                            Text("Your response")
                        }
                    }
                    .font(.headline)
                    .accessibilityAddTraits(.isHeader)
                }
                status(draft)
                EditorCard(headers: $headers) {
                    if headers {
                        HeadersEditor(headers: field(\.headers, of: draft))
                    } else if let file = draft.file {
                        Text("This mock sends the file \(file).")
                            .foregroundStyle(.secondary)
                            .padding(12)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    } else {
                        JSONEditor(
                            text: field(\.body, of: draft),
                            label: String(localized: "JSON of the answer"),
                            offersValues: true
                        )
                    }
                }
            }
        }
    }

    private func status(_ draft: ResponseDraft) -> some View {
        HStack(spacing: 6) {
            Picker("Status", selection: field(\.status, of: draft)) {
                ForEach(Self.codes, id: \.self) { Text(verbatim: $0).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            TextField("Status", text: field(\.status, of: draft))
                .textFieldStyle(.roundedBorder)
                .monospacedDigit()
                .multilineTextAlignment(.center)
                .frame(width: 56)
                .accessibilityLabel("Other status")
        }
    }

    private func field<Value>(
        _ path: WritableKeyPath<ResponseDraft, Value>,
        of draft: ResponseDraft
    ) -> Binding<Value> {
        Binding(
            get: { (model.response ?? draft)[keyPath: path] },
            set: { model.response?[keyPath: path] = $0 }
        )
    }
}

/// The frame around the body and the headers, with the switch between them.
private struct EditorCard<Content: View>: View {
    @Binding var headers: Bool
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            Picker("Part of the message", selection: $headers) {
                Text("Body").tag(false)
                Text("Headers").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            .padding(.vertical, 8)
            Divider()
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(.separator))
    }
}

/// The responses that go to the app without calling the server.
struct ReadyList: View {
    let model: PopupModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 2) {
                Text("Answer without calling the server")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .accessibilityAddTraits(.isHeader)
                ForEach(model.ready) { answer in
                    row(answer)
                }
                Button {
                    model.typeJSON()
                } label: {
                    line(tag: Text(verbatim: "{ }").foregroundStyle(.blue), name: Text("Type a JSON"))
                }
                .buttonStyle(.plain)
            }
        }
    }

    private func row(_ answer: ReadyAnswer) -> some View {
        HStack(spacing: 0) {
            Button {
                model.use(answer)
            } label: {
                line(tag: tag(answer), name: Text(verbatim: answer.name))
            }
            .buttonStyle(.plain)
            if answer.editable {
                Button {
                    Task { await model.edit(answer) }
                } label: {
                    Label("Edit \(answer.name) before returning it", systemImage: "pencil")
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .help("Edit before returning")
                .frame(width: 30)
            }
        }
    }

    private func tag(_ answer: ReadyAnswer) -> Text {
        guard let status = answer.status else {
            return Text("Failed").foregroundStyle(.red)
        }
        return Text(verbatim: String(status)).foregroundStyle(status >= 400 ? Color.red : .primary)
    }

    private func line(tag: Text, name: Text) -> some View {
        HStack(spacing: 8) {
            tag
                .fontWeight(.semibold)
                .monospacedDigit()
                .frame(width: 40, alignment: .leading)
            name
                .foregroundStyle(.primary)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 8)
        .frame(minHeight: 32)
        .contentShape(Rectangle())
    }
}
