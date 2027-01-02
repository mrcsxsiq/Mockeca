import SwiftUI

/// The frame of the sheets that add something: what it is, its fields, its content, and the
/// buttons.
struct FormSheet<Fields: View, Content: View>: View {
    let title: LocalizedStringKey
    let detail: Text
    let confirm: LocalizedStringKey
    /// Whether all that is needed was typed.
    let ready: Bool
    let problem: String?
    let cancel: () -> Void
    let done: () -> Void
    var size = CGSize(width: 660, height: 640)
    /// What goes beside the title.
    var accessory = AnyView(EmptyView())
    /// Said beside the buttons while there is no problem.
    var footnote: LocalizedStringKey?
    @ViewBuilder let fields: Fields
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title).font(.title2.weight(.bold))
                        detail.foregroundStyle(.secondary)
                    }
                    Spacer()
                    accessory
                }
                fields.textFieldStyle(.roundedBorder)
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
            Divider()
            content.frame(maxWidth: .infinity, maxHeight: .infinity)
            Divider()
            HStack {
                if let problem, !problem.isEmpty {
                    Text(verbatim: problem)
                        .foregroundStyle(.red)
                        .textSelection(.enabled)
                } else if let footnote {
                    Text(footnote).font(.callout).foregroundStyle(.secondary)
                }
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                    .keyboardShortcut(.cancelAction)
                Button(confirm, action: done)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!ready)
            }
            .padding(14)
        }
        .frame(width: size.width, height: size.height)
    }
}

/// What the response of a sheet is made of: its body and headers, or its file.
struct FormContent: View {
    let model: EndpointsModel
    let kind: FormKind
    @Binding var form: ResponseForm

    @State private var headers = false

    var body: some View {
        switch form.kind {
        case .json:
            VStack(spacing: 0) {
                Picker("Part of the mock", selection: $headers) {
                    Text("Body").tag(false)
                    Text("Headers").tag(true)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                Divider()
                if headers {
                    HeadersEditor(headers: $form.headers)
                } else {
                    JSONEditor(text: $form.body, label: String(localized: "Mock body"), offersValues: true)
                }
            }
        case .file:
            file
        case .noConnection:
            note(Text("The connection is dropped. There is no status or body to edit."))
        case .timeout:
            note(Text("The app is never answered. There is no status or body to edit."))
        }
    }

    private var file: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                if case let .file(source, contentType) = form.file {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: (source as NSString).lastPathComponent).fontWeight(.semibold)
                        Text(verbatim: contentType).font(.caption).foregroundStyle(.secondary)
                    }
                } else {
                    Text("No file").foregroundStyle(.secondary)
                }
                Spacer()
                Button("Choose File…") { model.chooseFile(for: kind) }
            }
            Text("The file is copied into the project folder. Its type goes in the Content-Type header.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .padding(20)
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private func note(_ text: Text) -> some View {
        text
            .foregroundStyle(.secondary)
            .padding(20)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
