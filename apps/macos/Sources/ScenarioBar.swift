import SwiftUI

/// What can be done with the scenario that is on, and how to run it with no window.
struct ScenarioBar: View {
    let model: ScenariosModel
    let scenario: ScenarioDetails
    let folder: URL

    @State private var name = ""
    @State private var copied: String?
    @State private var removing = false
    @FocusState private var naming: Bool

    var body: some View {
        let command = scenario.command(for: folder)
        HStack(spacing: 10) {
            Text("Active").fontWeight(.semibold)
            TextField("Scenario name", text: $name)
                .focused($naming)
                .onSubmit { rename() }
                .onChange(of: naming) { _, focused in
                    if !focused {
                        rename()
                    }
                }
                .frame(width: 190)
            Button("Duplicate") { Task { await model.duplicate(scenario.name) } }
            Button("Delete…") { removing = true }
            Spacer(minLength: 12)
            Text(verbatim: command)
                .font(.callout.monospaced())
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.middle)
                .textSelection(.enabled)
            Button(copied == command ? "Copied" : "Copy Command") {
                model.actions.copy(command)
                copied = command
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
        .onAppear { name = scenario.name }
        .confirmationDialog("Delete this scenario?", isPresented: $removing) {
            Button("Delete", role: .destructive) { Task { await model.remove(scenario.name) } }
        } message: {
            Text("\(scenario.name) is removed from the project.")
        }
    }

    private func rename() {
        let typed = name
        Task {
            if await !model.rename(scenario.name, to: typed) {
                name = scenario.name
            }
        }
    }
}
