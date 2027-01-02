/// The panel of the menu bar, over the engine.
extension Capture {
    var panelActions: PanelActions {
        PanelActions(
            endpoints: { await self.endpointActions.list() },
            scenarios: { await self.scenarioActions.list() },
            endpoint: { request in
                guard let engine = self.engine else { return nil }
                return await Task.detached { engine.nextTime(id: request, scenario: nil)?.endpoint }.value
            },
            answer: { endpoint, answer in
                // What is chosen for an endpoint is not for a scenario to decide.
                if self.scenario != nil {
                    self.choose(scenario: nil)
                }
                await self.endpointActions.answer(endpoint, answer)
            }
        )
    }

    /// The requests of the table, the newest first.
    var recentRequests: [UInt64] {
        Array(traffic.rows.reversed().lazy.compactMap(\.request).prefix(PanelModel.looked))
    }

    /// Everything goes to the server, and nothing in the project is lost: the scenario and the
    /// mocks are turned off, which skips the rules and the unmatched policy too.
    func sendEverythingToServer() {
        choose(scenario: nil)
        setMocksActive(false)
    }
}
