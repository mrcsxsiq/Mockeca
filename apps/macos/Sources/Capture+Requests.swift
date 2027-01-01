import AppKit

/// What is done with a request from its menus.
extension Capture {
    func requestMenu(for row: TrafficRow?, view: TrafficViewState) -> RequestMenu {
        RequestMenu(
            row: row,
            sides: row?.breakpoint.map(traffic.breakpoints.sides) ?? StopSides(),
            paused: paused,
            perform: { self.perform($0, on: $1, view: view) }
        )
    }

    private func perform(_ action: RequestAction, on row: TrafficRow, view: TrafficViewState) {
        switch action {
        case .mock: mock(row, view: view)
        case .stopAtRequest, .stopAtResponse:
            guard let place = row.breakpoint else { return }
            let breakpoint = place.atResponse(action == .stopAtResponse)
            setBreakpoint(breakpoint, enabled: !traffic.breakpoints.contains(breakpoint))
        case .repeatRequest: repeatRequest(row)
        case .copyCurl: copyCurl(of: row)
        case .remove: remove(row, view: view)
        case .save: Task { _ = await save(row) }
        case .saveAndEdit: Task { await saveAndEdit(row) }
        case .createRule: Task { await createRule(from: row) }
        }
    }

    /// Opens the row with the mock that was made of it, to edit.
    private func mock(_ row: TrafficRow, view: TrafficViewState) {
        view.selected = row.id
        Task {
            if await projectActions.mockResponse(row, row.mockName, false) != nil {
                view.tab = .mock
            }
        }
    }

    func repeatRequest(_ row: TrafficRow) {
        guard let engine, let request = row.request else { return }
        Task {
            await perform { try engine.repeatRequest(id: request) }
        }
    }

    private func copyCurl(of row: TrafficRow) {
        Task {
            guard let curl = await details(of: row)?.curl else {
                problem = String(localized: "The details of this request are no longer kept.")
                return
            }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(curl, forType: .string)
        }
    }

    /// Takes the row out, and forgets what was said in it. When it was the selected one, the
    /// next one on screen takes its place, so that the keyboard goes on from there.
    private func remove(_ row: TrafficRow, view: TrafficViewState) {
        if view.selected == row.id {
            let shown = view.shown(of: traffic.rows)
            let place = shown.firstIndex { $0.id == row.id }
            let others = shown.filter { $0.id != row.id }
            view.selected = place.flatMap { others.isEmpty ? nil : others[min($0, others.count - 1)].id }
        }
        if let request = row.request {
            engine?.forget(id: request)
        }
        traffic.remove(row.id)
    }
}
