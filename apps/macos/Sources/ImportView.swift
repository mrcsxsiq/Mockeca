import SwiftUI
import UniformTypeIdentifiers

/// The sheet that adds endpoints from a file or a command.
struct ImportView: View {
    @Bindable var model: ImportModel
    let project: String
    let close: () -> Void
    @State private var choosing = false

    var body: some View {
        FormSheet(
            title: "Import into \(project)",
            detail: Text("Endpoints are added to the project, with secrets hidden."),
            confirm: "Import ^[\(model.chosen.count) endpoint](inflect: true)",
            ready: !model.chosen.isEmpty && !model.adding,
            problem: model.problem,
            cancel: close,
            done: {
                Task {
                    if await model.add() {
                        close()
                    }
                }
            },
            size: CGSize(width: 720, height: 600),
            fields: { fields },
            content: { content }
        )
        .fileImporter(
            isPresented: $choosing,
            allowedContentTypes: [UTType(filenameExtension: "har") ?? .json, .json]
        ) { result in
            guard case let .success(url) = result else { return }
            Task { await model.read(url) }
        }
    }

    private var fields: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                card(.har, name: "HAR", detail: "Recorded HTTP sessions")
                card(.curl, name: "cURL", detail: "Paste the command")
            }
            if model.source == .curl {
                TextEditor(text: $model.command)
                    .font(.body.monospaced())
                    .autocorrectionDisabled()
                    .frame(height: 110)
                    .border(.separator)
                    .accessibilityLabel("cURL command")
                    .onChange(of: model.command) { Task { await model.refresh() } }
            } else {
                HStack {
                    if let name = model.fileName {
                        Text(verbatim: name).fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
                        if let preview = model.preview {
                            Text(
                                """
                                ^[\(Int(preview.requests)) request](inflect: true), \
                                ^[\(preview.items.count) endpoint](inflect: true)
                                """
                            )
                            .foregroundStyle(.secondary)
                        }
                    } else {
                        Text("No file chosen").foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button(model.fileName == nil ? "Choose File…" : "Replace File…") { choosing = true }
                }
            }
        }
    }

    private func card(_ source: ImportSource, name: String, detail: LocalizedStringKey) -> some View {
        let chosen = model.source == source
        return Button {
            Task { await model.pick(source) }
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: name).fontWeight(.semibold)
                Text(detail).font(.callout).foregroundStyle(.secondary)
            }
            .padding(10)
            .frame(width: 180, alignment: .leading)
            .background(chosen ? AnyShapeStyle(.tint.opacity(0.14)) : AnyShapeStyle(.clear))
            .overlay {
                RoundedRectangle(cornerRadius: 7)
                    .stroke(chosen ? AnyShapeStyle(.tint) : AnyShapeStyle(.separator))
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private var content: some View {
        VStack(spacing: 0) {
            if model.items.isEmpty {
                Text(
                    model.source == .curl
                        ? "Paste a cURL command to see the endpoint."
                        : "Choose a HAR file to see its endpoints."
                )
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    ForEach(Array(model.items.enumerated()), id: \.offset) { index, item in
                        row(item, at: index)
                    }
                }
                .listStyle(.inset)
            }
            if let note {
                note
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 8)
            }
        }
    }

    private func row(_ item: ImportItem, at index: Int) -> some View {
        HStack(spacing: 12) {
            Toggle(isOn: Binding(
                get: { !model.unchecked.contains(index) },
                set: { wanted in
                    if wanted {
                        model.unchecked.remove(index)
                    } else {
                        model.unchecked.insert(index)
                    }
                }
            )) {
                HStack(spacing: 12) {
                    Text(verbatim: item.method)
                        .font(.body.monospaced())
                        .frame(width: 64, alignment: .leading)
                    Text(verbatim: item.path).lineLimit(1).truncationMode(.middle)
                }
            }
            .help(Text(verbatim: item.host + item.path))
            Spacer()
            detail(of: item).foregroundStyle(.secondary)
            if item.exists {
                Picker("For the endpoint there is", selection: Binding(
                    get: { model.way(of: index) },
                    set: { model.ways[index] = $0 }
                )) {
                    Text("Merge responses").tag(ImportWay.merge)
                    Text("Replace responses").tag(ImportWay.replace)
                    Text("Create another").tag(ImportWay.another)
                }
                .labelsHidden()
                .fixedSize()
            }
        }
        .padding(.vertical, 2)
    }

    private func detail(of item: ImportItem) -> Text {
        guard model.source == .curl else {
            return Text("^[\(Int(item.responses)) response](inflect: true)")
        }
        let headers = Text("^[\(Int(item.headers)) header](inflect: true)")
        return item.hasBody ? Text("\(headers), with body") : headers
    }

    /// What is hidden or left behind.
    private var note: Text? {
        guard let preview = model.preview else { return nil }
        let secrets = preview.tokens + preview.cookies > 0
        if model.source == .curl {
            return secrets
                ? Text("Only the method and address are saved: the secrets are left out.")
                : Text("Only the method and address are saved.")
        }
        let hidden = Text(
            """
            ^[\(Int(preview.tokens)) secret](inflect: true) and \
            ^[\(Int(preview.cookies)) cookie](inflect: true) will be hidden.
            """
        )
        guard preview.skipped > 0 else { return secrets ? hidden : nil }
        let skipped = Text("^[\(Int(preview.skipped)) response](inflect: true) left out: not text, or too many.")
        return secrets ? Text("\(hidden) \(skipped)") : skipped
    }
}

/// Puts the sheet over the window.
struct ImportPresentation: ViewModifier {
    @Bindable var capture: Capture

    func body(content: Content) -> some View {
        content.sheet(isPresented: $capture.showingImport) {
            ImportView(model: capture.importer, project: capture.project ?? "") {
                capture.showingImport = false
            }
        }
    }
}
