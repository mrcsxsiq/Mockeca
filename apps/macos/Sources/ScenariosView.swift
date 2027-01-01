import SwiftUI

/// One column for each scenario, one row for each endpoint, and who answers where they meet
/// (screen 21).
struct ScenariosView: View {
    @Bindable var model: ScenariosModel
    /// The folder of the open project.
    let folder: URL?
    /// The scenario that is on.
    let active: String?
    /// Changes when the project may hold something else.
    let reload: String
    let openProjects: () -> Void

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .task(id: reload) { await model.load() }
            .alert(
                "Something went wrong",
                isPresented: Binding(get: { model.problem != nil }, set: { if !$0 { model.problem = nil } }),
                presenting: model.problem
            ) { _ in
                Button("OK") {}
            } message: { problem in
                Text(verbatim: problem)
            }
    }

    @ViewBuilder private var content: some View {
        if folder == nil {
            ContentUnavailableView {
                Label("No project open", systemImage: "folder")
            } description: {
                Text("Scenarios are saved in a project.")
            } actions: {
                Button("All Projects…", action: openProjects)
                    .buttonStyle(.borderedProminent)
            }
        } else if model.scenarios.isEmpty {
            ContentUnavailableView {
                Label("No scenario", systemImage: "square.3.layers.3d")
            } description: {
                Text("A scenario turns on several mocks at once, with one choice for each endpoint.")
            } actions: {
                Button("New Scenario") { Task { await model.add() } }
                    .buttonStyle(.borderedProminent)
            }
        } else {
            VStack(spacing: 0) {
                ScenarioTable(model: model, active: active)
                if let folder, let scenario = model.scenarios.first(where: { $0.name == active }) {
                    Divider()
                    ScenarioBar(model: model, scenario: scenario, folder: folder)
                        .id(scenario.name)
                }
            }
        }
    }
}

private struct ScenarioTable: View {
    let model: ScenariosModel
    let active: String?

    private static let lead: CGFloat = 220
    private static let column: CGFloat = 190

    var body: some View {
        ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 0) {
                header
                Divider()
                ScrollView(.vertical) {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(model.endpoints) { endpoint in
                            row(Text(verbatim: endpoint.name), Text(verbatim: endpoint.kind)) { scenario in
                                choice(of: endpoint, in: scenario)
                            }
                        }
                        Divider()
                        row(Text("Rules"), Text("Which ones stay on")) { rules(of: $0) }
                        row(Text("Unmatched requests"), Text("Applies to everything else")) { unmatched(of: $0) }
                    }
                }
            }
            .frame(width: Self.lead + Self.column * CGFloat(model.scenarios.count), alignment: .leading)
        }
    }

    private var header: some View {
        HStack(spacing: 0) {
            Text("Endpoint")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .padding(.leading, 20)
                .padding(.bottom, 10)
                .frame(width: Self.lead, alignment: .bottomLeading)
                .frame(maxHeight: .infinity, alignment: .bottom)
            ForEach(model.scenarios, id: \.name) { scenario in
                title(of: scenario)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func title(of scenario: ScenarioDetails) -> some View {
        let isActive = scenario.name == active
        let mocks = scenario.mocks(among: model.endpoints)
        let count = Text("^[\(mocks) mock](inflect: true)")
        return Button {
            model.actions.activate(scenario.name)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: isActive ? "largecircle.fill.circle" : "circle")
                    .foregroundStyle(isActive ? Color.orange : Color.secondary)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: scenario.name)
                        .fontWeight(.semibold)
                        .lineLimit(2)
                    (isActive ? Text("Active, \(count)") : count)
                        .font(.caption)
                        .foregroundStyle(isActive ? Color.orange : Color.secondary)
                }
            }
            .padding(12)
            .frame(width: Self.column, alignment: .topLeading)
            .frame(maxHeight: .infinity, alignment: .top)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .background(tint(isActive))
        .accessibilityAddTraits(isActive ? .isSelected : [])
    }

    private func row(
        _ title: Text,
        _ note: Text,
        @ViewBuilder cell: @escaping (ScenarioDetails) -> some View
    ) -> some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 1) {
                title.fontWeight(.medium).lineLimit(2)
                note.font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            .padding(.leading, 20)
            .frame(width: Self.lead, alignment: .leading)
            ForEach(model.scenarios, id: \.name) { scenario in
                cell(scenario)
                    .labelsHidden()
                    .frame(width: Self.column - 20, alignment: .leading)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 8)
                    .background(tint(scenario.name == active))
            }
        }
    }

    private func tint(_ isActive: Bool) -> Color {
        isActive ? Color.accentColor.opacity(0.1) : .clear
    }

    private func choice(of endpoint: EndpointInfo, in scenario: ScenarioDetails) -> some View {
        let chosen = scenario.choices[endpoint.id] ?? .real
        return Picker(
            "\(endpoint.name) in \(scenario.name)",
            selection: Binding(
                get: { chosen },
                set: { choice in Task { await model.set(choice, for: endpoint.id, in: scenario.name) } }
            )
        ) {
            Text("Real server").tag(ScenarioChoice.real)
            if !endpoint.mocks.isEmpty {
                Divider()
                ForEach(endpoint.mocks, id: \.id) { mock in
                    Text(verbatim: mock.name).tag(ScenarioChoice.mock(id: mock.id))
                }
            }
            Divider()
            Text("Server error").tag(ScenarioChoice.serverError)
            Text("No connection").tag(ScenarioChoice.noConnection)
            Text("Stop at breakpoint").tag(ScenarioChoice.breakpoint)
        }
        .marked(chosen != .real)
    }

    private func rules(of scenario: ScenarioDetails) -> some View {
        Picker(
            "Rules in \(scenario.name)",
            selection: Binding(
                get: { scenario.rules },
                set: { rules in Task { await model.set(rules: rules, in: scenario.name) } }
            )
        ) {
            Text("Project rules").tag(ScenarioRules.project)
            Text("None").tag(ScenarioRules.off)
            if !model.rules.isEmpty {
                Divider()
                ForEach(model.rules) { rule in
                    Text(verbatim: rule.name).tag(ScenarioRules.only(id: rule.id))
                }
            }
        }
        .marked(scenario.rules != .project)
    }

    private func unmatched(of scenario: ScenarioDetails) -> some View {
        // The status of a policy that returns an error is kept while another is chosen.
        var status = UnmatchedChoice.defaultStatus
        if case let .error(current) = scenario.unmatched {
            status = current
        }
        let chosen = UnmatchedChoice(scenario.unmatched)
        return Picker(
            "Unmatched requests in \(scenario.name)",
            selection: Binding(
                get: { chosen },
                set: { choice in
                    Task { await model.set(unmatched: choice.policy(status: status), in: scenario.name) }
                }
            )
        ) {
            ForEach(UnmatchedChoice.allCases) { choice in
                Text(choice.title).tag(choice)
            }
        }
        .marked(chosen != .pass)
    }
}

private extension View {
    /// What is not left as it comes stands out.
    func marked(_ changed: Bool) -> some View {
        tint(changed ? .orange : nil)
            .padding(2)
            .background(changed ? Color.orange.opacity(0.15) : .clear, in: RoundedRectangle(cornerRadius: 7))
    }
}

private extension EndpointInfo {
    /// The path, or the operation of a GraphQL endpoint.
    var name: String {
        if case let .graphql(operation) = request.matching {
            return operation
        }
        return request.path
    }

    /// The method, or that it is a GraphQL operation.
    var kind: String {
        if case .graphql = request.matching {
            return "GraphQL"
        }
        return request.method
    }
}
