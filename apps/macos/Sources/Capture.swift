import AppKit
import Observation

/// The engine and what the window shows of it.
@MainActor @Observable
final class Capture {
    /// The default port of SPEC section 12.
    nonisolated static let port: UInt16 = 9090

    let traffic = TrafficModel()
    let projects = ProjectList()
    let pairing = PairingModel()
    private var networkWatch: NetworkWatch?
    /// The folder of the open project.
    private(set) var projectFolder: URL?
    /// The part of the app on screen.
    var page = Page.traffic
    /// Whether the list of projects is on screen.
    var showingProjects = false
    /// A response to open on the screen of the saved endpoints.
    var reveal: MockRef?
    /// A rule to open on the screen of the rules.
    var revealRule: RuleReveal?
    /// "Save everything that passes": every answer of the server is recorded. Off each time the
    /// app opens.
    var savesAll = false
    private(set) var listeningPort: UInt16?
    /// Names of the devices connected.
    private(set) var devices: [String] = []
    private(set) var connecting = false
    /// The name of the open project.
    private(set) var project: String?
    /// What that project holds and does.
    private(set) var summary = ProjectSummary.empty
    /// The active scenario of the project.
    private(set) var scenario: String?
    /// While paused, traffic goes straight to the server, unseen.
    private(set) var paused = false
    private(set) var mocksActive = true
    private(set) var breakpointsActive = true
    /// Counts what may have changed what the inspector shows of the project.
    private(set) var revision = 0
    /// Something to tell the user that is not a failure.
    var notice: String?
    var problem: String?

    private(set) var engine: Engine?
    private var events: Task<Void, Never>?

    func start() {
        guard engine == nil else { return }
        do {
            engine = try Engine()
        } catch {
            problem = message(of: error)
            return
        }
        guard let engine else { return }

        let (stream, continuation) = AsyncStream.makeStream(of: [TrafficEvent].self)
        events = Task {
            for await batch in stream {
                traffic.apply(batch)
                ask(about: batch)
                if savesAll, project != nil {
                    saveAll(in: batch)
                }
                report(projectProblemsIn: batch)
                if batch.contains(.projectChanged) {
                    refreshSummary()
                    revision += 1
                }
            }
        }
        let listener = Listener(continuation)
        Task {
            listeningPort = await perform { try engine.start(port: Self.port, listener: listener) }
            pairing.actions = pairingActions
            pairing.named = { [traffic] in traffic.name(address: $0, $1) }
            await pairing.load()
            networkWatch = NetworkWatch { [pairing] in await pairing.networkChanged() }
        }
    }

    /// A device of the network that waits has to be seen, with the app behind others too.
    private func ask(about batch: [TrafficEvent]) {
        for case let .deviceAsks(address, name) in batch {
            pairing.asks(address, name: name)
            NSApp.requestUserAttention(.informationalRequest)
        }
    }

    func connectEmulators() {
        let installation = String(
            localized: """
            To read HTTPS, install the certificate once: search for "CA certificate" in the Settings of the \
            emulator and pick mockeca-ca.crt in Downloads.
            """
        )
        connect(then: installation, ownPorts: true) { try $0.connectEmulators() }
    }

    func connectSimulators() {
        connect(then: nil, ownPorts: false) { try $0.connectSimulators() }
    }

    func disconnect() {
        guard let engine, !connecting else { return }
        connecting = true
        Task {
            let failures = await perform { engine.disconnect() } ?? []
            report(failures)
            if let listeningPort {
                traffic.forgetName(port: listeningPort)
            }
            devices = []
            connecting = false
        }
    }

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

    func open(_ folder: URL) async {
        guard let engine else { return }
        let opened: Void? = await perform { try engine.openProject(folder: folder.path) }
        if opened != nil {
            project = folder.deletingPathExtension().lastPathComponent
            projectFolder = URL(filePath: folder.path, directoryHint: .isDirectory)
            projects.opened(folder)
            // The engine starts a project with no scenario.
            scenario = nil
            refreshSummary()
        }
    }

    func closeProject() {
        engine?.closeProject()
        project = nil
        projectFolder = nil
        scenario = nil
        refreshSummary()
    }

    func setPaused(_ paused: Bool) {
        engine?.setPaused(paused: paused)
        self.paused = paused
    }

    func setMocksActive(_ active: Bool) {
        engine?.setMocksActive(active: active)
        mocksActive = active
    }

    func setBreakpointsActive(_ active: Bool) {
        engine?.setBreakpointsActive(active: active)
        breakpointsActive = active
    }

    func choose(scenario name: String?) {
        guard let engine, engine.setScenario(name: name) else { return }
        scenario = name
        refreshSummary()
    }

    /// The engine keeps a scenario on under its new name; this says which name that is.
    func scenarioWasRenamed(_ old: String, to new: String) {
        if scenario == old {
            scenario = new
        }
    }

    /// Changes what happens to a request with no mock, also in the open project.
    func setUnmatched(_ policy: UnmatchedPolicy) {
        guard let engine else { return }
        Task {
            await perform { try engine.setUnmatched(policy: policy) }
            projectWasWritten()
        }
    }

    /// What the window shows of the project is read again after writing to it.
    func projectWasWritten() {
        refreshSummary()
        revision += 1
    }

    private func refreshSummary() {
        guard let engine else { return }
        // A scenario that the files no longer have is not active anymore.
        if let scenario, !engine.summary().scenarios.contains(scenario) {
            _ = engine.setScenario(name: nil)
            self.scenario = nil
        }
        summary = engine.summary()
    }

    /// What was said in a request, read away from the main thread: a large body takes a moment.
    func details(of row: TrafficRow) async -> ExchangeDetails? {
        guard let engine, let request = row.request else { return nil }
        return await Task.detached { engine.details(id: request) }.value
    }

    /// Empties the table and forgets what was said.
    func clear() {
        traffic.clear()
        engine?.clearDetails()
    }

    func read(host: String) {
        engine?.readHost(host: host)
        traffic.markRead(host: host)
    }

    /// The tag of a row: sets a breakpoint before the server, or removes those of either side.
    func toggleBreakpoint(_ breakpoint: Breakpoint) {
        let sides = [breakpoint.atResponse(false), breakpoint.atResponse(true)]
        let set = sides.filter(traffic.breakpoints.contains)
        if set.isEmpty {
            setBreakpoint(breakpoint, enabled: true)
        } else {
            set.forEach { setBreakpoint($0, enabled: false) }
        }
    }

    func setBreakpoint(_ breakpoint: Breakpoint, enabled: Bool) {
        engine?.setBreakpoint(
            method: breakpoint.method,
            host: breakpoint.host,
            path: breakpoint.path,
            atResponse: breakpoint.atResponse,
            on: enabled
        )
        traffic.setBreakpoint(breakpoint, enabled: enabled)
    }

    func resume(_ held: HeldRequest) {
        _ = engine?.continueRequest(id: held.id)
        traffic.release(held.id)
    }

    /// Closes the popup of a request the app gave up on.
    func dismiss(_ held: HeldRequest) {
        traffic.release(held.id)
    }

    /// Called while quitting: it returns once the devices have their settings back.
    func stop() {
        // What fails here is tried again by the helper once the app is gone.
        _ = engine?.stop()
        engine = nil
        events?.cancel()
        listeningPort = nil
        devices = []
    }

    /// `ownPorts` says whether each device connected sends to a port of its own.
    private func connect(
        then instructions: String?,
        ownPorts: Bool,
        _ work: @escaping @Sendable (Engine) throws -> [ConnectedDevice]
    ) {
        guard let engine, !connecting else { return }
        connecting = true
        Task {
            if let connected = await perform({ try work(engine) }) {
                for device in connected {
                    // The simulators and this Mac share a port, and cannot be told apart.
                    let name = ownPorts ? device.name : String(localized: "iOS Simulator")
                    traffic.name(port: device.port, name, ownPort: ownPorts)
                }
                let names = connected.map(\.name)
                devices.append(contentsOf: names.filter { !devices.contains($0) })
                notice = instructions
            }
            connecting = false
        }
    }

    /// Engine calls can take seconds, so they are made away from the main actor.
    func perform<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async -> T? {
        do {
            return try await Task.detached(operation: work).value
        } catch {
            problem = message(of: error)
            return nil
        }
    }

    private func report(projectProblemsIn batch: [TrafficEvent]) {
        for case let .projectProblem(reason) in batch {
            problem = String(localized: "The project was not read again, so what was read before stays.\n\(reason)")
        }
    }

    private func report(_ failures: [String]) {
        guard !failures.isEmpty else { return }
        let commands = failures.joined(separator: "\n")
        problem = String(localized: "Some settings could not be restored. Run these yourself:\n\(commands)")
    }

    func message(of error: any Error) -> String {
        if case let EngineError.Failed(message) = error {
            return message
        }
        return error.localizedDescription
    }
}

extension ProjectSummary {
    /// With no project open.
    static let empty = ProjectSummary(endpoints: 0, mocked: 0, rules: 0, scenarios: [], unmatched: .pass)
}

/// Receives the batches of the engine, on its threads, and passes them on in order.
private final class Listener: TrafficListener {
    private let continuation: AsyncStream<[TrafficEvent]>.Continuation

    init(_ continuation: AsyncStream<[TrafficEvent]>.Continuation) {
        self.continuation = continuation
    }

    func received(events: [TrafficEvent]) {
        continuation.yield(events)
    }
}
