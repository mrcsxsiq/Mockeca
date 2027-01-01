import SwiftUI

/// The saved endpoints: the list, what the chosen one is for, and its response (screen 13).
struct EndpointsView: View {
    let model: EndpointsModel
    /// Whether a project is open.
    let hasProject: Bool
    /// Changes when the project may hold something else.
    let reload: String
    let openProjects: () -> Void

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .task(id: reload) { await model.load() }
            // What is typed in a response is written once the typing pauses.
            .task(id: model.draft) {
                try? await Task.sleep(for: .milliseconds(600))
                guard !Task.isCancelled else { return }
                await model.save()
            }
            .onDisappear { Task { await model.save() } }
    }

    @ViewBuilder private var content: some View {
        if !hasProject {
            ContentUnavailableView {
                Label("No project open", systemImage: "folder")
            } description: {
                Text("Endpoints are saved in a project.")
            } actions: {
                Button("All Projects…", action: openProjects)
                    .buttonStyle(.borderedProminent)
            }
        } else if model.endpoints.isEmpty {
            ContentUnavailableView(
                "No saved endpoint",
                systemImage: "bookmark",
                description: Text("Use Mock this response on a request of the traffic.")
            )
        } else {
            HSplitView {
                EndpointList(model: model)
                    .frame(minWidth: 180, idealWidth: 230, maxWidth: 300)
                if model.endpoint != nil {
                    EndpointSettings(model: model)
                        .frame(minWidth: 250, idealWidth: 280, maxWidth: 320)
                    ResponseEditor(model: model)
                        .frame(minWidth: 330, maxWidth: .infinity, maxHeight: .infinity)
                        .layoutPriority(1)
                }
            }
        }
    }
}
