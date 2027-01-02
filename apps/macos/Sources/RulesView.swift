import SwiftUI

/// The rules: the list in the order they are tried, the chosen one and its tester (screen 20).
struct RulesView: View {
    @Bindable var model: RulesModel
    /// Whether a project is open.
    let hasProject: Bool
    /// Changes when the project may hold something else.
    let reload: String
    let samples: [RuleSample]
    let openProjects: () -> Void

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .task(id: reload) {
                model.samples = samples
                await model.load()
            }
            // What is typed is written once the typing pauses.
            .task(id: model.draft) {
                try? await Task.sleep(for: .milliseconds(600))
                guard !Task.isCancelled else { return }
                await model.save()
            }
            .task(id: model.draft) { await model.tryOut() }
            // The first request to arrive is tried; after it, the one on screen stays.
            .onChange(of: samples) { _, samples in
                model.samples = samples
                if model.tried == nil {
                    Task { await model.tryOut() }
                }
            }
            .onDisappear { Task { await model.save() } }
            .alert(
                "Something went wrong",
                isPresented: Binding(
                    get: { model.removalRefused != nil },
                    set: { if !$0 { model.removalRefused = nil } }
                ),
                presenting: model.removalRefused
            ) { _ in
                Button("OK") {}
            } message: { reason in
                Text(verbatim: reason)
            }
    }

    @ViewBuilder private var content: some View {
        if !hasProject {
            ContentUnavailableView {
                Label("No project open", systemImage: "folder")
            } description: {
                Text("Rules are saved in a project.")
            } actions: {
                Button("All Projects…", action: openProjects)
                    .buttonStyle(.borderedProminent)
            }
        } else if model.rules.isEmpty {
            ContentUnavailableView {
                Label("No rule", systemImage: "arrow.triangle.branch")
            } description: {
                Text("A rule changes the answers that match it: the status, the body, the wait or the connection.")
            } actions: {
                Button("New Rule") { Task { await model.add() } }
                    .buttonStyle(.borderedProminent)
            }
        } else {
            HSplitView {
                RuleList(model: model)
                    .frame(minWidth: 220, idealWidth: 300, maxWidth: 380)
                VStack(spacing: 0) {
                    RuleEditor(model: model)
                        .frame(maxHeight: .infinity)
                    Divider()
                    RuleTester(model: model)
                        .frame(height: 260)
                }
                .frame(minWidth: 480, maxWidth: .infinity, maxHeight: .infinity)
                .layoutPriority(1)
            }
        }
    }
}
