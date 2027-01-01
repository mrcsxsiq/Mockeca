import Foundation
import Observation

/// The saved endpoints, and the response being edited.
@MainActor @Observable
final class EndpointsModel {
    /// The endpoints that share a heading of the list.
    struct Group: Identifiable, Equatable {
        let name: String
        let endpoints: [EndpointInfo]

        var id: String {
            name
        }
    }

    var actions = EndpointActions.none
    private(set) var endpoints: [EndpointInfo] = []
    private(set) var selected: String?
    /// The response shown in the editor, which need not be the one in use.
    private(set) var shown: String?
    var draft: MockDraft?
    /// What the project has of it.
    private var saved: MockDetails?
    /// The endpoint the draft is of.
    private var drafted: String?

    var endpoint: EndpointInfo? {
        endpoints.first { $0.id == selected }
    }

    var inUse: String? {
        if case let .mock(id) = endpoint?.answer { id } else { nil }
    }

    var groups: [Group] {
        let byName = Dictionary(grouping: endpoints) { Self.group(of: $0.request) }
        return byName.keys.sorted().map { name in
            let endpoints = (byName[name] ?? []).sorted {
                ($0.request.path, $0.request.method) < ($1.request.path, $1.request.method)
            }
            return Group(name: name, endpoints: endpoints)
        }
    }

    /// The first word of the path that says what the endpoint is about.
    static func group(of request: EndpointRequest) -> String {
        if case .graphql = request.matching {
            return "GraphQL"
        }
        let word = request.path.split(separator: "/").first { segment in
            let version = segment.first == "v" && segment.dropFirst().allSatisfy(\.isNumber)
            return segment != "api" && !version && !segment.hasPrefix(":") && segment != "*"
        }
        guard let word else { return "/" }
        return word.prefix(1).uppercased() + word.dropFirst()
    }

    /// Reads the project again. What is being typed stays, unless the response changed
    /// elsewhere.
    func load() async {
        endpoints = await actions.list()
        if endpoint == nil {
            selected = groups.first?.endpoints.first?.id
        }
        if !(endpoint?.mocks.contains { $0.id == shown } ?? false) {
            shown = inUse ?? endpoint?.mocks.first?.id
        }
        await readShown()
    }

    private func readShown() async {
        var mock: MockDetails?
        if let selected, let shown {
            mock = await actions.mock(MockRef(endpoint: selected, mock: shown))
        }
        if mock != saved || drafted != selected {
            draft = mock.map(MockDraft.init)
            saved = mock
            drafted = selected
        }
    }

    /// Writes what was edited of the response.
    func save() async {
        guard let draft, let saved, let drafted else { return }
        let changed = draft.details(over: saved)
        guard changed != saved else { return }
        self.saved = changed
        await actions.changeMock(drafted, changed)
        await load()
    }

    func select(endpoint id: String?) async {
        guard id != selected else { return }
        await save()
        selected = id
        shown = nil
        await load()
    }

    func show(mock id: String) async {
        guard id != shown else { return }
        await save()
        shown = id
        await readShown()
    }

    func change(_ request: EndpointRequest) async {
        guard let endpoint, endpoint.request != request else { return }
        await save()
        await actions.change(endpoint.id, request)
        await load()
    }

    /// Makes the shown response the one in use, or goes back to the server if it is.
    func toggleUse() async {
        guard let selected, let shown else { return }
        await save()
        await actions.answer(selected, inUse == shown ? .real : .mock(id: shown))
        await load()
    }

    /// What a response is tagged with in the list, as the mode has it.
    func tag(of mock: String) -> String? {
        switch endpoint?.mode {
        case .fixed:
            inUse == mock ? String(localized: "In use") : nil
        case let .sequence(steps, _):
            steps.firstIndex { $0.answer == mock }.map { String(localized: "Step \($0 + 1)") }
        case let .random(shares):
            shares.first { $0.answer == mock }.map { "\($0.percent)%" }
        case nil:
            nil
        }
    }

    /// Changes how the endpoint picks its answer, starting from the shown response.
    func set(mode: ModeKind) async {
        guard let endpoint, ModeKind(endpoint.mode) != mode, let first = shown ?? endpoint.mocks.first?.id else {
            return
        }
        await save()
        switch mode {
        case .fixed:
            await actions.answer(endpoint.id, .mock(id: first))
        case .sequence:
            await actions.sequence(endpoint.id, [SequenceStep(answer: first, times: 1)], false)
        case .random:
            await actions.random(endpoint.id, [Share(answer: first, percent: 100)])
        }
        await load()
    }

    func set(steps: [SequenceStep], restarts: Bool) async {
        guard let selected else { return }
        await save()
        await actions.sequence(selected, steps, restarts)
        await load()
    }

    func set(shares: [Share]) async {
        guard let selected else { return }
        await save()
        await actions.random(selected, shares)
        await load()
    }

    func restartSequence() async {
        guard let selected else { return }
        await actions.restart(selected)
    }

    /// What is said of the file the response sends: its size and its type.
    func about(file: String) -> String {
        let size = actions.fileSize(file).map { ByteCountFormatter.string(fromByteCount: Int64($0), countStyle: .file) }
        let type = draft?.headers.first { $0.name.caseInsensitiveCompare("content-type") == .orderedSame }?.value
        return [size, type].compactMap(\.self).joined(separator: ", ")
    }

    /// Changes what the shown response is made of. A file is asked for.
    func set(content: ContentKind) async {
        guard let selected, let shown else { return }
        let new: NewContent? = switch content {
        case .json: .json
        case .file: actions.chooseFile()
        case .noConnection: .noConnection
        case .timeout: .timeout
        }
        guard let new else { return }
        await save()
        await actions.content(MockRef(endpoint: selected, mock: shown), new)
        await load()
    }

    func addMock(named name: String) async {
        guard let selected else { return }
        await save()
        if let made = await actions.newMock(selected, name) {
            shown = made.mock
        }
        await load()
    }

    func remove(mock id: String) async {
        guard let selected else { return }
        if id == shown {
            draft = nil
            saved = nil
        } else {
            await save()
        }
        await actions.removeMock(MockRef(endpoint: selected, mock: id))
        await load()
    }

    func remove(endpoint id: String) async {
        if id == selected {
            draft = nil
            saved = nil
        }
        await actions.remove(id)
        await load()
    }
}
