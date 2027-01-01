import SwiftUI

/// The chosen mock of the endpoint, to edit (SPEC section 7).
struct MockTab: View {
    let call: NextCall
    /// Makes a mock of the visible response. Nil when there is none.
    let mock: (() -> Void)?

    @State private var headers = false

    var body: some View {
        if let draft = call.draft {
            VStack(spacing: 0) {
                bar(draft)
                Divider()
                content(draft)
            }
        } else {
            VStack(alignment: .leading, spacing: 12) {
                Text(call.chosenMock == nil
                    ? "This endpoint has no mock in use. Turn the response you are viewing into an editable mock."
                    : "This mock cannot be read.")
                    .foregroundStyle(.secondary)
                if call.chosenMock == nil {
                    Button("Mock this response") { mock?() }
                        .buttonStyle(.borderedProminent)
                        .disabled(mock == nil)
                }
            }
            .padding(16)
        }
    }

    private func bar(_ draft: MockDraft) -> some View {
        HStack(spacing: 8) {
            Picker("Part of the mock", selection: $headers) {
                Text("Body").tag(false)
                Text("Headers").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            Spacer()
            if draft.failure == nil {
                Text("Status")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                TextField("Status", text: field(\.status, of: draft))
                    .frame(width: 48)
                    .textFieldStyle(.roundedBorder)
                    .monospacedDigit()
            }
            Picker("How long it applies", selection: field(\.once, of: draft)) {
                Text("Always").tag(false)
                Text("Only once").tag(true)
            }
            .labelsHidden()
            .fixedSize()
        }
        .controlSize(.small)
        .padding(.horizontal, 10)
        .frame(height: 34)
    }

    @ViewBuilder
    private func content(_ draft: MockDraft) -> some View {
        if draft.failure != nil {
            note(Text("The connection is dropped. There is no status or body to edit."))
        } else if headers {
            HeadersEditor(headers: field(\.headers, of: draft))
        } else if let file = draft.file {
            note(Text("This mock sends the file \(file)."))
        } else {
            JSONEditor(text: field(\.body, of: draft), label: String(localized: "Mock body"), offersValues: true)
        }
    }

    private func field<Value>(_ path: WritableKeyPath<MockDraft, Value>, of draft: MockDraft) -> Binding<Value> {
        Binding(
            get: { (call.draft ?? draft)[keyPath: path] },
            set: { call.draft?[keyPath: path] = $0 }
        )
    }

    private func note(_ text: Text) -> some View {
        text
            .foregroundStyle(.secondary)
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
