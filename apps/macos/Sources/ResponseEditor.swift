import SwiftUI

/// What a response is made of, as the picker has it.
enum ContentKind: CaseIterable, Identifiable {
    case json, file, noConnection, timeout

    var id: Self {
        self
    }

    init(_ draft: MockDraft) {
        switch draft.failure {
        case .noConnection: self = .noConnection
        case .timeout: self = .timeout
        case nil: self = draft.file == nil ? .json : .file
        }
    }

    var title: LocalizedStringKey {
        switch self {
        case .json: "JSON"
        case .file: "File"
        case .noConnection: "No connection"
        case .timeout: "Timeout"
        }
    }
}

/// The right column: the shown response, to edit and to put in use.
struct ResponseEditor: View {
    let model: EndpointsModel

    @State private var headers = false

    var body: some View {
        if let draft = model.draft {
            VStack(spacing: 0) {
                bar(draft)
                Divider()
                HStack {
                    Picker("Part of the mock", selection: $headers) {
                        Text("Body").tag(false)
                        Text("Headers").tag(true)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                    Spacer()
                    Picker("Type of response", selection: Binding(
                        get: { ContentKind(draft) },
                        set: { kind in Task { await model.set(content: kind) } }
                    )) {
                        ForEach(ContentKind.allCases) { kind in
                            Text(kind.title).tag(kind)
                        }
                    }
                    .labelsHidden()
                    .fixedSize()
                }
                .padding(10)
                if Self.stillHidden(draft) {
                    Label("This response still has (hidden) values.", systemImage: "exclamationmark.triangle")
                        .font(.caption)
                        .foregroundStyle(.orange)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 10)
                        .padding(.bottom, 6)
                }
                Divider()
                content(draft)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        } else {
            Text("No response yet. Add one with New response.")
                .foregroundStyle(.secondary)
                .padding(20)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    /// Whether a value that was hidden when it was saved is still to be typed.
    static func stillHidden(_ draft: MockDraft) -> Bool {
        draft.body.contains("(hidden)") || draft.headers.contains { $0.value.contains("(hidden)") }
    }

    /// On one line where it fits, and on two in a narrow window.
    private func bar(_ draft: MockDraft) -> some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) {
                name(draft)
                answer(draft)
                use(draft)
            }
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 10) {
                    name(draft)
                    use(draft)
                }
                HStack(spacing: 10) {
                    answer(draft)
                }
            }
        }
        .textFieldStyle(.roundedBorder)
        .padding(12)
    }

    private func name(_ draft: MockDraft) -> some View {
        TextField("Response name", text: field(\.name, of: draft), prompt: Text("Response name"))
            .labelsHidden()
            .fontWeight(.semibold)
            .frame(minWidth: 100, idealWidth: 150)
    }

    /// The status and the delay of the response.
    @ViewBuilder
    private func answer(_ draft: MockDraft) -> some View {
        if draft.failure == nil {
            Text("Status").foregroundStyle(.secondary).fixedSize()
            TextField("Status", text: field(\.status, of: draft))
                .labelsHidden()
                .monospacedDigit()
                .frame(width: 48)
        }
        Picker("Delay", selection: field(\.delayMs, of: draft)) {
            ForEach(Self.delays(with: draft.delayMs), id: \.self) { milliseconds in
                Self.delayName(milliseconds).tag(milliseconds)
            }
        }
        .fixedSize()
    }

    /// Only a fixed answer is one response: the other modes pick among them.
    @ViewBuilder
    private func use(_ draft: MockDraft) -> some View {
        if model.endpoint?.mode == .fixed {
            let used = model.inUse == draft.id
            Button(used ? "Back to the server" : "Use this response") {
                Task { await model.toggleUse() }
            }
            .buttonStyle(.borderedProminent)
            .tint(used ? .orange : .accentColor)
            .fixedSize()
        }
    }

    /// The delays of the quick menus, and the one a file may have.
    static func delays(with current: UInt64) -> [UInt64] {
        Set([0, 500, 2000, 10000, current]).sorted()
    }

    static func delayName(_ milliseconds: UInt64) -> Text {
        switch milliseconds {
        case 0: Text("None")
        case ..<1000: Text("\(Int(milliseconds)) ms")
        default: Text("\((Double(milliseconds) / 1000).formatted()) s")
        }
    }

    @ViewBuilder
    private func content(_ draft: MockDraft) -> some View {
        if draft.failure == .noConnection {
            note(Text("The connection is dropped. There is no status or body to edit."))
        } else if draft.failure == .timeout {
            note(Text("The app is never answered. There is no status or body to edit."))
        } else if headers {
            HeadersEditor(headers: field(\.headers, of: draft))
        } else if let file = draft.file {
            sent(file)
        } else {
            JSONEditor(text: field(\.body, of: draft), label: String(localized: "Mock body"), offersValues: true)
                // What can be undone belongs to one response.
                .id(draft.id)
        }
    }

    private func field<Value>(_ path: WritableKeyPath<MockDraft, Value>, of draft: MockDraft) -> Binding<Value> {
        Binding(
            get: { (model.draft ?? draft)[keyPath: path] },
            set: { model.draft?[keyPath: path] = $0 }
        )
    }

    private func sent(_ file: String) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 14) {
                Image(systemName: "doc")
                    .font(.largeTitle)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: (file as NSString).lastPathComponent)
                        .fontWeight(.semibold)
                        .textSelection(.enabled)
                    Text(verbatim: model.about(file: file))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("Replace…") { Task { await model.set(content: .file) } }
            }
            .padding(16)
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(.quaternary, style: StrokeStyle(lineWidth: 1, dash: [4]))
            )
            Text("The file is copied into the project folder. Its type goes in the Content-Type header.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func note(_ text: Text) -> some View {
        text
            .foregroundStyle(.secondary)
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
