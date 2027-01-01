import SwiftUI

/// How an endpoint is told apart, as the picker has it.
enum MatchKind: CaseIterable, Identifiable {
    case path, query, body, graphql

    var id: Self {
        self
    }

    init(_ matching: MatchBy) {
        switch matching {
        case .path: self = .path
        case .query: self = .query
        case .body: self = .body
        case .graphql: self = .graphql
        }
    }

    var title: LocalizedStringKey {
        switch self {
        case .path: "Method and path"
        case .query: "Path and URL parameters"
        case .body: "Path and body field"
        case .graphql: "GraphQL operation"
        }
    }

    /// With nothing filled in yet.
    var empty: MatchBy {
        switch self {
        case .path: .path
        case .query: .query(params: [])
        case .body: .body(field: "", value: "")
        case .graphql: .graphql(operation: "")
        }
    }

    /// The parameters as one line, `a=1&b=2`.
    static func line(of params: [NameValue]) -> String {
        params.map { "\($0.name)=\($0.value)" }.joined(separator: "&")
    }

    static func params(of line: String) -> [NameValue] {
        line.split(separator: "&").compactMap { pair in
            let parts = pair.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            let name = parts[0].trimmingCharacters(in: .whitespaces)
            return name.isEmpty ? nil : NameValue(name: name, value: parts.count > 1 ? String(parts[1]) : "")
        }
    }
}

/// The middle column: which calls the endpoint is for, and its responses.
struct EndpointSettings: View {
    let model: EndpointsModel

    var body: some View {
        ScrollView {
            if let endpoint = model.endpoint {
                VStack(alignment: .leading, spacing: 16) {
                    RequestFields(request: endpoint.request) { request in
                        Task { await model.change(request) }
                    }
                    // Each endpoint has its own fields: what is typed does not follow another.
                    .id(endpoint.id)
                    mode(of: endpoint)
                    ResponseList(model: model, endpoint: endpoint)
                }
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private func mode(of endpoint: EndpointInfo) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("How to respond").font(.headline)
            Picker("How to respond", selection: Binding(
                get: { ModeKind(endpoint.mode) },
                set: { mode in Task { await model.set(mode: mode) } }
            )) {
                ForEach(ModeKind.allCases) { mode in
                    Text(mode.title).tag(mode)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            // There is nothing to pick from.
            .disabled(endpoint.mocks.isEmpty)
            switch endpoint.mode {
            case .fixed:
                EmptyView()
            case let .sequence(steps, restarts):
                SequenceEditor(
                    mocks: endpoint.mocks,
                    recorded: model.recordingChoices,
                    steps: steps,
                    restarts: restarts
                ) { steps, restarts in
                    Task { await model.set(steps: steps, restarts: restarts) }
                } restart: {
                    Task { await model.restartSequence() }
                }
            case let .random(shares):
                RandomEditor(mocks: model.recordingChoices + endpoint.mocks, shares: shares) { shares in
                    Task { await model.set(shares: shares) }
                }
                .id(endpoint.id)
            }
        }
    }
}

private struct RequestFields: View {
    let request: EndpointRequest
    let change: (EndpointRequest) -> Void

    @State private var draft: EndpointRequest
    @State private var params: String
    @FocusState private var typing: Bool

    init(request: EndpointRequest, change: @escaping (EndpointRequest) -> Void) {
        self.request = request
        self.change = change
        _draft = State(initialValue: request)
        _params = State(initialValue: Self.line(of: request.matching))
    }

    private static func line(of matching: MatchBy) -> String {
        if case let .query(params) = matching {
            return MatchKind.line(of: params)
        }
        return ""
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Path").font(.headline)
                TextField("Path", text: $draft.path)
                    .monospaced()
                    .labelsHidden()
                    .focused($typing)
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("Match by").font(.headline)
                Picker("Match by", selection: kind) {
                    ForEach(MatchKind.allCases) { kind in
                        Text(kind.title).tag(kind)
                    }
                }
                .labelsHidden()
                matchFields
            }
            HStack(spacing: 8) {
                Text("Stop at").font(.headline)
                Toggle("Request", isOn: stop(\.stopsRequest))
                Toggle("Response", isOn: stop(\.stopsResponse))
            }
            .toggleStyle(.checkbox)
            .fixedSize()
        }
        .textFieldStyle(.roundedBorder)
        .onSubmit { commit() }
        .onChange(of: typing) { _, typing in
            if !typing {
                commit()
            }
        }
        .onChange(of: request) { _, request in
            draft = request
            params = Self.line(of: request.matching)
        }
    }

    @ViewBuilder private var matchFields: some View {
        switch draft.matching {
        case .path:
            EmptyView()
        case .query:
            TextField("URL parameters", text: $params, prompt: Text(verbatim: "page=2&sort=name"))
                .monospaced()
                .labelsHidden()
                .focused($typing)
        case let .body(field, value):
            HStack(spacing: 6) {
                TextField("Field", text: Binding(
                    get: { field },
                    set: { draft.matching = .body(field: $0, value: value) }
                ), prompt: Text("Field"))
                    .focused($typing)
                TextField("Value", text: Binding(
                    get: { value },
                    set: { draft.matching = .body(field: field, value: $0) }
                ), prompt: Text("Value"))
                    .focused($typing)
            }
            .monospaced()
            .labelsHidden()
        case let .graphql(operation):
            TextField("Operation name", text: Binding(
                get: { operation },
                set: { draft.matching = .graphql(operation: $0) }
            ), prompt: Text("Operation name"))
                .monospaced()
                .labelsHidden()
                .focused($typing)
        }
    }

    private var kind: Binding<MatchKind> {
        Binding(
            get: { MatchKind(draft.matching) },
            set: { kind in
                draft.matching = kind.empty
                params = ""
                commit()
            }
        )
    }

    private func stop(_ side: WritableKeyPath<EndpointRequest, Bool>) -> Binding<Bool> {
        Binding(
            get: { draft[keyPath: side] },
            set: {
                draft[keyPath: side] = $0
                commit()
            }
        )
    }

    /// Writes what was typed, when it is a path.
    private func commit() {
        var changed = draft
        if case .query = changed.matching {
            changed.matching = .query(params: MatchKind.params(of: params))
        }
        guard changed != request, changed.path.hasPrefix("/") else { return }
        change(changed)
    }
}

private struct ResponseList: View {
    let model: EndpointsModel
    let endpoint: EndpointInfo

    @State private var removing: MockChoice?
    @State private var forgetting: RecordingInfo?

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("Recorded from the server")
                .font(.headline)
                .padding(.bottom, 4)
            ForEach(model.recordings, id: \.id) { recording in
                row(recording)
            }
            if model.recordings.isEmpty {
                Text("None yet.")
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 6)
            }
            Text("Mocks")
                .font(.headline)
                .padding(.top, 10)
                .padding(.bottom, 4)
            ForEach(endpoint.mocks, id: \.id) { mock in
                row(mock)
            }
            Button("New response…", systemImage: "plus") {
                model.open(.response)
            }
            .buttonStyle(.borderless)
            .padding(.top, 4)
        }
        .confirmationDialog(
            "Delete this response?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { mock in
            Button("Delete", role: .destructive) { Task { await model.remove(mock: mock.id) } }
        } message: { mock in
            Text("\(mock.name) is removed from the project.")
        }
        .confirmationDialog(
            "Delete this recording?",
            isPresented: Binding(get: { forgetting != nil }, set: { if !$0 { forgetting = nil } }),
            presenting: forgetting
        ) { recording in
            Button("Delete", role: .destructive) { Task { await model.remove(recording: recording.id) } }
        } message: { _ in
            Text("It is kept only on this computer, and cannot be brought back.")
        }
    }

    private func row(_ recording: RecordingInfo) -> some View {
        line(
            status: recording.status,
            name: EndpointsModel.when(recording.recordedAtMs),
            tag: nil,
            chosen: model.recording == recording.id
        ) {
            Task { await model.show(recording: recording.id) }
        }
        .contextMenu {
            Button("Delete Recording…", role: .destructive) { forgetting = recording }
        }
    }

    private func row(_ mock: MockChoice) -> some View {
        line(status: mock.status, name: mock.name, tag: model.tag(of: mock.id), chosen: model.shown == mock.id) {
            Task { await model.show(mock: mock.id) }
        }
        .contextMenu {
            Button("Delete Response…", role: .destructive) { removing = mock }
        }
    }

    private func line(
        status: UInt16?,
        name: String,
        tag: String?,
        chosen: Bool,
        show: @escaping () -> Void
    ) -> some View {
        Button(action: show) {
            HStack(spacing: 8) {
                Text(verbatim: status.map { String($0) } ?? "—")
                    .fontWeight(.semibold)
                    .monospacedDigit()
                    .foregroundStyle((status ?? 500) >= 400 ? Color.red : Color.primary)
                    .frame(width: 30, alignment: .leading)
                Text(verbatim: name).lineLimit(1)
                Spacer(minLength: 0)
                if let tag {
                    Text(verbatim: tag)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.orange)
                }
            }
            .padding(.horizontal, 6)
            .frame(height: 28)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .background(
            chosen ? Color.accentColor.opacity(0.15) : .clear,
            in: RoundedRectangle(cornerRadius: 6)
        )
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}
