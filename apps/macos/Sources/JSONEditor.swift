import SwiftUI

/// The JSON editor used everywhere (SPEC section 4). Formatting and the preview are the
/// engine's, which works on the text: numbers and strings stay as they were typed.
struct JSONEditor: View {
    @Binding var text: String
    /// What the text is, for VoiceOver.
    let label: String
    /// Whether dynamic values can be inserted.
    var offersValues = false

    @AppStorage("jsonColors") private var colored = true
    @State private var controller = JSONTextController()
    /// The text with its values filled in, while the preview is on.
    @State private var preview: String?

    var body: some View {
        VStack(spacing: 0) {
            toolbar
            Divider()
            ZStack {
                JSONTextView(
                    text: $text,
                    label: label,
                    colored: colored,
                    editable: preview == nil,
                    controller: controller
                )
                // Over the editor, which keeps what can be undone.
                if let preview {
                    JSONTextView(text: .constant(preview), label: label, colored: colored, editable: false)
                }
            }
        }
    }

    private var toolbar: some View {
        let problem = jsonErrorLine(text: text)
        let formatted = jsonFormatted(text: text)
        let isFormatted = formatted == text.trimmingCharacters(in: .whitespacesAndNewlines)

        return HStack(spacing: 12) {
            status(problem)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            if offersValues {
                Menu("Insert value") {
                    ForEach(DynamicValue.all) { value in
                        Button {
                            controller.insert(value)
                        } label: {
                            Text(verbatim: "\(value.title)  \(value.placeholder)")
                        }
                    }
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .disabled(preview != nil)
            }
            if text.contains("{{") {
                Toggle("Preview", isOn: Binding(get: { preview != nil }, set: { show(preview: $0) }))
                    .toggleStyle(.button)
            }
            Button(isFormatted ? "Compact" : "Format") {
                reformat(isFormatted ? jsonCompacted(text: text) : formatted)
            }
            .disabled(problem != nil || preview != nil)
            Toggle(isOn: $colored) {
                Label("Syntax colors", systemImage: "paintpalette")
            }
            .labelStyle(.iconOnly)
            .toggleStyle(.button)
            .help("Syntax colors")
        }
        .buttonStyle(.borderless)
        .controlSize(.small)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
    }

    @ViewBuilder
    private func status(_ problem: UInt32?) -> some View {
        if preview != nil {
            Text("Preview with sample values").foregroundStyle(.secondary)
        } else if text.allSatisfy(\.isWhitespace) {
            Text(verbatim: "")
        } else if let problem {
            Text("Invalid JSON on line \(Int(problem))").foregroundStyle(.red)
        } else {
            Text("Valid JSON").foregroundStyle(.secondary)
        }
    }

    private func show(preview shown: Bool) {
        preview = shown ? jsonPreview(text: text) : nil
    }

    private func reformat(_ result: String?) {
        guard let result else { return }
        // A file ends with a return: it stays there.
        controller.replaceAll(with: text.hasSuffix("\n") ? result + "\n" : result)
    }
}

/// The editor when there is only something to read, such as a captured body or a command. JSON
/// comes indented and can be made compact; other text stays as it is.
struct JSONViewer: View {
    let text: String
    /// What the text is, for VoiceOver.
    let label: String

    @AppStorage("jsonColors") private var colored = true
    /// The text indented, when it is JSON.
    @State private var formatted: String?
    /// The text with no space, while it is shown so.
    @State private var compacted: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Text("Read only")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if formatted != nil {
                    Button(compacted == nil ? "Compact" : "Format") {
                        compacted = compacted == nil ? jsonCompacted(text: text) : nil
                    }
                    Toggle(isOn: $colored) {
                        Label("Syntax colors", systemImage: "paintpalette")
                    }
                    .labelStyle(.iconOnly)
                    .toggleStyle(.button)
                    .help("Syntax colors")
                }
            }
            .buttonStyle(.borderless)
            .controlSize(.small)
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            Divider()
            JSONTextView(
                text: .constant(compacted ?? formatted ?? text),
                label: label,
                colored: colored && formatted != nil,
                editable: false
            )
        }
        .task(id: text) {
            formatted = jsonFormatted(text: text)
            compacted = nil
        }
    }
}
