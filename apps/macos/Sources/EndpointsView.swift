import SwiftUI

/// The saved endpoints: the list, what the chosen one is for, and its response (screen 13).
struct EndpointsView: View {
    @Bindable var model: EndpointsModel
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
            .sheet(item: $model.form) { kind in
                switch kind {
                case .endpoint: NewEndpointView(model: model)
                case .response: NewResponseView(model: model)
                }
            }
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
            ContentUnavailableView {
                Label("No saved endpoint", systemImage: "bookmark")
            } description: {
                Text("Save a request of the traffic, or add an endpoint the server does not have.")
            } actions: {
                Button("New Endpoint…") { model.open(.endpoint) }
                    .buttonStyle(.borderedProminent)
            }
        } else {
            HSplitView {
                EndpointList(model: model)
                    .frame(minWidth: 180, idealWidth: 230, maxWidth: 300)
                if model.endpoint != nil {
                    EndpointSettings(model: model)
                        .frame(minWidth: 250, idealWidth: 280, maxWidth: 320)
                    shown
                        .frame(minWidth: 330, maxWidth: .infinity, maxHeight: .infinity)
                        .layoutPriority(1)
                }
            }
        }
    }

    /// The right column: a recording, which is only read, or a response to edit.
    @ViewBuilder private var shown: some View {
        if let recording = model.recordings.first(where: { $0.id == model.recording }), let details = model.recorded {
            RecordingView(model: model, recording: recording, details: details)
        } else {
            ResponseEditor(model: model)
        }
    }
}
