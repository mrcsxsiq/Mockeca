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
                        FixedNote(text: Text("The body is not text or is too large to show. It goes as it is."))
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

/// The answer held for the app, to edit.
struct AnswerPane: View {
    let model: PopupModel

    @State private var headers = false

    var body: some View {
        if let draft = model.answer {
            VStack(alignment: .leading, spacing: 10) {
                StatusPicker(status: field(\.status, of: draft))
                EditorCard(headers: $headers) {
                    if headers {
                        HeadersEditor(headers: field(\.headers, of: draft))
                    } else if draft.fixedBody != nil {
                        FixedNote(text: Text("The body is not text or is too large to show. It goes as it is."))
                    } else {
                        JSONEditor(
                            text: field(\.body, of: draft),
                            label: String(localized: "Response body"),
                            offersValues: true
                        )
                    }
                }
            }
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func field<Value>(_ path: WritableKeyPath<AnswerDraft, Value>, of draft: AnswerDraft) -> Binding<Value> {
        Binding(
            get: { (model.answer ?? draft)[keyPath: path] },
            set: { model.answer?[keyPath: path] = $0 }
        )
    }
}

/// A response being edited before it is returned.
struct ResponsePane: View {
    let model: PopupModel

    @State private var headers = false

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
                StatusPicker(status: field(\.status, of: draft))
                EditorCard(headers: $headers) {
                    if headers {
                        HeadersEditor(headers: field(\.headers, of: draft))
                    } else if let file = draft.file {
                        FixedNote(text: Text("This mock sends the file \(file)."))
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

/// The usual status codes, and a field for any other.
private struct StatusPicker: View {
    @Binding var status: String

    private static let codes = ["200", "400", "401", "404", "500"]

    var body: some View {
        HStack(spacing: 6) {
            Picker("Status", selection: $status) {
                ForEach(Self.codes, id: \.self) { Text(verbatim: $0).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            TextField("Status", text: $status)
                .textFieldStyle(.roundedBorder)
                .monospacedDigit()
                .multilineTextAlignment(.center)
                .frame(width: 56)
                .accessibilityLabel("Other status")
        }
    }
}

/// What stands where an editor cannot.
private struct FixedNote: View {
    let text: Text

    var body: some View {
        text
            .foregroundStyle(.secondary)
            .padding(12)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// Why the app is gone, and how to make it wait longer.
struct GaveUpNote: View {
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 5) {
                Text("The app decides how long to wait")
                    .font(.headline)
                    .accessibilityAddTraits(.isHeader)
                Text("Raise the limit in the debug build to get more time at the breakpoint.")
                    .foregroundStyle(.secondary)
                    .padding(.bottom, 7)
                setting(Text("iOS, URLSessionConfiguration"), "timeoutIntervalForRequest = 300")
                setting(Text("Android, OkHttpClient.Builder"), "readTimeout(5, TimeUnit.MINUTES)")
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func setting(_ title: Text, _ code: String) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            title.font(.caption.weight(.semibold))
            Text(verbatim: code)
                .monospaced()
                .textSelection(.enabled)
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
        }
        .padding(.bottom, 7)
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

/// The responses that can be given to the app with one click.
struct ReadyList: View {
    let model: PopupModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 2) {
                title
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

    private var title: Text {
        if model.gaveUp {
            return Text("Answer on the next attempt")
        }
        return model.held.atResponse ? Text("Replace the response with") : Text("Answer without calling the server")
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
