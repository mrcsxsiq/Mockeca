import Observation

/// What the panel of the menu bar reads from the project and writes to it.
@MainActor
struct PanelActions {
    var endpoints: () async -> [EndpointInfo]
    var scenarios: () async -> [ScenarioDetails]
    /// The endpoint that answers requests like a captured one.
    var endpoint: (_ request: UInt64) async -> String?
    /// Chooses who answers an endpoint, which turns off the scenario that is on.
    var answer: (_ endpoint: String, NextAnswer) async -> Void

    static let none = PanelActions(
        endpoints: { [] },
        scenarios: { [] },
        endpoint: { _ in nil },
        answer: { _, _ in }
    )
}

/// The endpoints the panel offers: those just called, and then those that are mocked.
@MainActor @Observable
final class PanelModel {
    static let shown = 4
    /// How far back the traffic is looked at.
    static let looked = 30

    var actions = PanelActions.none
    private(set) var endpoints: [EndpointInfo] = []
    private(set) var scenarios: [ScenarioDetails] = []

    /// `requests` are the captured ones, the newest first.
    func load(recent requests: [UInt64]) async {
        let all = await actions.endpoints()
        var ids: [String] = []
        for request in requests.prefix(Self.looked) where ids.count < Self.shown {
            if let id = await actions.endpoint(request), !ids.contains(id) {
                ids.append(id)
            }
        }
        for endpoint in all where ids.count < Self.shown && endpoint.mocked && !ids.contains(endpoint.id) {
            ids.append(endpoint.id)
        }
        endpoints = ids.compactMap { id in all.first { $0.id == id } }
        scenarios = await actions.scenarios()
    }

    /// Who answers `endpoint` now: what the scenario that is on says, or else the endpoint.
    func answer(of endpoint: EndpointInfo, scenario: String?) -> NextAnswer {
        guard let scenario = scenarios.first(where: { $0.name == scenario }) else { return endpoint.answer }
        return switch scenario.choices[endpoint.id] {
        case nil, .real: .real
        case let .mock(id): .mock(id: id)
        case .serverError: .serverError
        case .noConnection: .noConnection
        case .breakpoint: .breakpoint
        }
    }

    /// The choices of `endpoint`, with the one in use among them.
    func options(for endpoint: EndpointInfo, current: NextAnswer, unmatched: UnmatchedPolicy) -> [AnswerOption] {
        let next = NextTime(
            endpoint: endpoint.id,
            answer: current,
            mocks: endpoint.mocks,
            once: false,
            delayMs: 0,
            unmatched: unmatched
        )
        var options = AnswerOption.all(next)
        // "No mock" is how an endpoint starts, and not something to choose here.
        if current != .unmatched {
            options.removeAll { $0.answer == .unmatched }
        }
        return options
    }
}
