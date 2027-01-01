import SwiftUI

/// The list of projects, to open one or make another (screen 36).
struct ProjectsView: View {
    let projects: ProjectList
    /// The folder of the open project.
    let open: URL?
    let card: (ProjectList.Entry) async -> ProjectCard?
    let choose: (URL) -> Void
    /// Why it was not made, or `nil`.
    let create: (NewProject) async -> String?
    let close: () -> Void

    @State private var creating = false
    @State private var draft = NewProject()
    @State private var working = false
    @State private var failure: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Projects")
                    .font(.title2.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                if !projects.entries.isEmpty {
                    Button(creating ? "Cancel" : "New project") { creating.toggle() }
                        .buttonStyle(.borderedProminent)
                }
                Button("Done", action: close)
                    .keyboardShortcut(.cancelAction)
            }
            .padding(EdgeInsets(top: 20, leading: 24, bottom: 12, trailing: 24))
            if creating || projects.entries.isEmpty {
                form
            }
            List {
                ForEach(projects.entries) { entry in
                    ProjectRow(entry: entry, isOpen: entry.id == open?.path, card: card) {
                        choose(entry.folder)
                        close()
                    }
                    .contextMenu {
                        Button("Remove from list") { projects.remove(entry) }
                    }
                    .listRowSeparator(.hidden)
                    .listRowBackground(
                        RoundedRectangle(cornerRadius: 9)
                            .fill(entry.id == open?.path ? Color.accentColor.opacity(0.15) : .clear)
                            .padding(.horizontal, 10)
                    )
                }
            }
            .scrollContentBackground(.hidden)
            Divider()
            Text("Each project is a folder of JSON files. You can version it in Git and share it with your team.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 24)
                .padding(.vertical, 14)
        }
        .frame(width: 600, height: 560)
    }

    private var form: some View {
        Form {
            TextField("Name", text: $draft.name, prompt: Text("App name"))
            TextField("Hosts", text: $draft.hosts, prompt: Text(verbatim: "api.yourapp.example, *.yourapp.example"))
                .autocorrectionDisabled()
            LabeledContent("Folder") {
                Text(verbatim: (draft.folder(in: .homeDirectory).path as NSString).abbreviatingWithTildeInPath)
                    .monospaced()
                    .textSelection(.enabled)
            }
            // Nothing captured is ever written with its secrets.
            Toggle("Hide tokens and cookies when saving", isOn: .constant(true))
                .disabled(true)
                .help("Secrets are always hidden before anything is saved")
            if let failure {
                Text(verbatim: failure).foregroundStyle(.red)
            }
            Button("Create project") {
                Task {
                    working = true
                    failure = await create(draft)
                    if failure == nil {
                        close()
                    }
                    working = false
                }
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(!draft.valid || working)
        }
        .onChange(of: draft) { failure = nil }
        .padding(16)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
        .padding(.horizontal, 24)
        .padding(.bottom, 12)
    }
}

private struct ProjectRow: View {
    let entry: ProjectList.Entry
    let isOpen: Bool
    let card: (ProjectList.Entry) async -> ProjectCard?
    let choose: () -> Void

    @State private var read: ProjectCard?
    @State private var missing = false

    var body: some View {
        Button(action: choose) {
            HStack(spacing: 14) {
                Image(systemName: "folder")
                    .font(.title2)
                    .foregroundStyle(isOpen ? Color.orange : .secondary)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: entry.name).fontWeight(.semibold)
                    hosts.foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                VStack(alignment: .trailing, spacing: 2) {
                    if let read {
                        Text("""
                        ^[\(Int(read.endpoints)) endpoint](inflect: true), \
                        ^[\(Int(read.rules)) rule](inflect: true)
                        """)
                    }
                    if isOpen {
                        Text("Open now")
                    } else {
                        Text(entry.openedAt, format: .relative(presentation: .named))
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            .padding(.vertical, 6)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(missing)
        .task(id: isOpen) {
            read = await card(entry)
            missing = read == nil
        }
    }

    private var hosts: Text {
        if missing {
            return Text("This folder is gone or cannot be read")
        }
        return Text(verbatim: read?.hosts.joined(separator: ", ") ?? " ")
    }
}
