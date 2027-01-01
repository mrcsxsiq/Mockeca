import SwiftUI

/// The right column: the shown response, to edit and to put in use.
struct ResponseEditor: View {
    let model: EndpointsModel

    @State private var headers = false

    var body: some View {
        if let draft = model.draft {
            VStack(spacing: 0) {
                bar(draft)
                Divider()
                Picker("Part of the mock", selection: $headers) {
                    Text("Body").tag(false)
                    Text("Headers").tag(true)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                .frame(maxWidth: .infinity, alignment: .leading)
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
        if !draft.failure {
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

    private func use(_ draft: MockDraft) -> some View {
        let used = model.inUse == draft.id
        return Button(used ? "Back to the server" : "Use this response") {
            Task { await model.toggleUse() }
        }
        .buttonStyle(.borderedProminent)
        .tint(used ? .orange : .accentColor)
        .fixedSize()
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
        if draft.failure {
            note(Text("The connection is dropped. There is no status or body to edit."))
        } else if headers {
            HeadersEditor(headers: field(\.headers, of: draft))
        } else if let file = draft.file {
            note(Text("This mock sends the file \(file)."))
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

    private func note(_ text: Text) -> some View {
        text
            .foregroundStyle(.secondary)
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
