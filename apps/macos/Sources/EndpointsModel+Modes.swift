import Foundation

/// How the endpoint picks its answer, and what a response is made of.
extension EndpointsModel {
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

    /// A step that names a recording uses a response made of it.
    func set(steps: [SequenceStep], restarts: Bool) async {
        guard let selected else { return }
        await save()
        var resolved: [SequenceStep] = []
        for step in steps {
            await resolved.append(SequenceStep(answer: response(for: step.answer), times: step.times))
        }
        await actions.sequence(selected, resolved, restarts)
        await load()
    }

    func set(shares: [Share]) async {
        guard let selected else { return }
        await save()
        var resolved: [Share] = []
        for share in shares {
            let answer = await response(for: share.answer)
            // Two recordings that say the same are one response.
            if let same = resolved.firstIndex(where: { $0.answer == answer }) {
                resolved[same].percent += share.percent
            } else {
                resolved.append(Share(answer: answer, percent: share.percent))
            }
        }
        await actions.random(selected, resolved)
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
}
