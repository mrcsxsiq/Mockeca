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
    /// What was saved from the server of the chosen endpoint, the newest first.
    private(set) var recordings: [RecordingInfo] = []
    /// The shown recording, when what is shown is not a response of the project.
    private(set) var recording: String?
    private(set) var recorded: RecordingDetails?
    /// The sheet that is open, and what is typed in each.
    var form: FormKind?
    var formProblem: String?
    var newEndpoint = ResponseForm()
    var newResponse = ResponseForm()
    /// A response to open at the next reading.
    var reveal: MockRef?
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
        if let reveal {
            selected = reveal.endpoint
            shown = reveal.mock
            hideRecording()
            self.reveal = nil
        }
        if endpoint == nil {
            selected = groups.first?.endpoints.first?.id
        }
        recordings = if let selected {
            await actions.recordings(selected)
        } else {
            []
        }
        if !recordings.contains(where: { $0.id == recording }) {
            hideRecording()
        }
        if recording == nil {
            if !(endpoint?.mocks.contains { $0.id == shown } ?? false) {
                shown = inUse ?? endpoint?.mocks.first?.id
            }
            // With no response of the project, what was recorded is shown.
            if shown == nil, let newest = recordings.first {
                await read(recording: newest.id)
            }
        }
        await readShown()
    }

    private func hideRecording() {
        recording = nil
        recorded = nil
    }

    private func read(recording id: String) async {
        guard let selected else { return }
        recorded = await actions.recording(RecordingRef(endpoint: selected, recording: id))
        recording = recorded == nil ? nil : id
        shown = recorded == nil ? shown : nil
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
        hideRecording()
        await load()
    }

    func show(recording id: String) async {
        guard id != recording else { return }
        await save()
        await read(recording: id)
        await readShown()
    }

    func show(mock id: String) async {
        guard id != shown else { return }
        await save()
        shown = id
        hideRecording()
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
