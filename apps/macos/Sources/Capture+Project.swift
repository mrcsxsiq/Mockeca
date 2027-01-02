import AppKit

/// What the inspector reads from the open project and writes to it.
extension Capture {
    var projectActions: ProjectActions {
        ProjectActions(
            next: { await self.next(of: $0) },
            mock: { mock in
                guard let engine = self.engine else { return nil }
                return await Task.detached { engine.mock(mock: mock) }.value
            },
            choose: { row, answer in
                await self.write(for: row) { try $0.chooseAnswer(id: $1, answer: answer) }
                // What is chosen for a request is not for a scenario to decide.
                if self.scenario != nil {
                    self.choose(scenario: nil)
                }
            },
            setDelay: { row, milliseconds in
                await self.write(for: row) { try $0.setDelay(id: $1, delayMs: milliseconds) }
            },
            mockResponse: { row, name, ofServer in
                let made = await self.write(for: row) {
                    try $0.mockResponse(id: $1, name: name, ofServer: ofServer)
                }
                if made != nil, self.scenario != nil {
                    self.choose(scenario: nil)
                }
                return made
            },
            change: { endpoint, mock in
                guard let engine = self.engine else { return }
                await self.perform { try engine.changeMock(endpoint: endpoint, changed: mock) }
            }
        )
    }

    private func next(of row: TrafficRow) async -> NextTime? {
        guard let engine, let request = row.request else { return nil }
        let scenario = scenario
        let next = await Task.detached { engine.nextTime(id: request, scenario: scenario) }.value
        // With no project, the policy of the sidebar is still what happens.
        return next ?? NextTime(
            endpoint: nil,
            answer: .unmatched,
            mocks: [],
            once: false,
            delayMs: 0,
            unmatched: summary.unmatched
        )
    }

    /// Writes to the project out of a request, asking for a folder when no project is open.
    @discardableResult
    func write<T: Sendable>(
        for row: TrafficRow,
        _ work: @escaping @Sendable (Engine, UInt64) throws -> T
    ) async -> T? {
        guard let engine, let request = row.request, await hasProject() else { return nil }
        let done = await perform { try work(engine, request) }
        projectWasWritten()
        return done
    }

    /// Asks for a project folder when none is open.
    func hasProject() async -> Bool {
        if project != nil {
            return true
        }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.message = String(localized: "Mocks are saved in a project folder. Choose one, or make a new one.")
        panel.prompt = String(localized: "Use Folder")
        guard let engine, panel.runModal() == .OK, let folder = panel.url else { return false }
        let made: Void? = await perform { try engine.createProject(folder: folder.path, hosts: []) }
        guard made != nil else { return false }
        await open(folder)
        return project != nil
    }
}

/// Opening the folder of a project.
extension Capture {
    /// Asks for a project folder, whose mocks, rules and scenarios then answer.
    func chooseProject() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.message = String(localized: "Choose a project folder, such as Name.mockeca.")
        guard panel.runModal() == .OK, let folder = panel.url else { return }
        openProject(at: folder)
    }

    func openProject(at folder: URL) {
        Task { await open(folder) }
    }
}
