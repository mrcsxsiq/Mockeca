import SwiftUI

extension EndpointInfo: Identifiable {
    /// What it is called in the list.
    var title: String {
        if case let .graphql(operation) = request.matching {
            return "GraphQL \(operation)"
        }
        return "\(request.method) \(request.path)"
    }

    var stops: StopSides {
        StopSides(request: request.stopsRequest, response: request.stopsResponse)
    }

    /// Who answers it, as the list says it.
    var answeredBy: Text {
        switch answer {
        case let .mock(id):
            Text("Mocking: \(mocks.first { $0.id == id }?.name ?? id)")
        case .sequence: Text("In sequence")
        case .random: Text("Random")
        default: Text("Real server")
        }
    }

    var mocked: Bool {
        switch answer {
        case .mock, .sequence, .random: true
        default: false
        }
    }
}

struct EndpointList: View {
    let model: EndpointsModel

    @State private var removing: EndpointInfo?

    var body: some View {
        List(selection: Binding(
            get: { model.selected },
            set: { id in Task { await model.select(endpoint: id) } }
        )) {
            ForEach(model.groups) { group in
                Section {
                    ForEach(group.endpoints) { endpoint in
                        row(endpoint)
                            .tag(endpoint.id)
                            .listRowSeparator(.hidden)
                            .contextMenu {
                                Button("Delete Endpoint…", role: .destructive) { removing = endpoint }
                            }
                    }
                } header: {
                    Text(verbatim: group.name)
                }
            }
        }
        .onDeleteCommand { removing = model.endpoint }
        .confirmationDialog(
            "Delete this endpoint?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { endpoint in
            Button("Delete", role: .destructive) { Task { await model.remove(endpoint: endpoint.id) } }
        } message: { endpoint in
            Text("\(endpoint.title) and its responses are removed from the project.")
        }
    }

    private func row(_ endpoint: EndpointInfo) -> some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: endpoint.title)
                    .fontWeight(.medium)
                    .lineLimit(2)
                endpoint.answeredBy
                    .font(.caption)
                    .foregroundStyle(endpoint.mocked ? Color.orange : Color.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            if endpoint.stops.any {
                Image(nsImage: BreakpointMark.image(endpoint.stops))
                    .foregroundStyle(.blue)
                    .accessibilityLabel("Stops at a breakpoint")
            }
        }
        .padding(.vertical, 2)
    }
}
