import SwiftUI

/// The headers of a message, to edit or only to read (SPEC section 8).
struct HeadersEditor: View {
    @Binding var headers: [HeaderLine]
    var readOnly = false
    /// What the list that is only read says when it has nothing.
    var empty: LocalizedStringKey = "No headers."

    @FocusState private var focused: HeaderLine.ID?

    var body: some View {
        ScrollView {
            Group {
                if !readOnly {
                    editor
                } else if headers.isEmpty {
                    Text(empty)
                        .foregroundStyle(.secondary)
                } else {
                    list
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
        }
    }

    private var editor: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach($headers) { $line in
                HStack(spacing: 6) {
                    TextField("Name", text: $line.name)
                        .focused($focused, equals: line.id)
                        .frame(minWidth: 100, idealWidth: 200, maxWidth: 220)
                    TextField("Value", text: $line.value)
                        .monospaced()
                        .accessibilityLabel("Value of \(line.name)")
                        .frame(minWidth: 140, maxWidth: .infinity)
                    Button {
                        headers.removeAll { $0.id == line.id }
                    } label: {
                        Label("Remove \(line.name)", systemImage: "xmark")
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .help("Remove \(line.name)")
                }
            }
            Button("Add header") {
                let line = HeaderLine(name: "", value: "")
                headers.append(line)
                focused = line.id
            }
            .buttonStyle(.link)
        }
        // A system field does not turn quotes into typographic ones, which a header needs.
        .textFieldStyle(.roundedBorder)
        .autocorrectionDisabled()
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(headers) { line in
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Text(verbatim: line.name)
                        .foregroundStyle(.secondary)
                        .frame(width: 180, alignment: .leading)
                    Text(verbatim: line.value)
                        .monospaced()
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .textSelection(.enabled)
                .padding(.vertical, 6)
                .accessibilityElement(children: .combine)
                Divider()
            }
        }
    }
}
