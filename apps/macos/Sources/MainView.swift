import SwiftUI

struct MainView: View {
    @Bindable var capture: Capture
    @State private var view = TrafficViewState()
    @State private var endpoints = EndpointsModel()
    @State private var rules = RulesModel()
    @State private var scenarios = ScenariosModel()

    var body: some View {
        NavigationSplitView {
            Sidebar(capture: capture)
                .navigationSplitViewColumnWidth(min: 190, ideal: 208, max: 280)
        } detail: {
            switch capture.page {
            case .endpoints: savedEndpoints
            case .rules: rulesPage
            case .scenarios: scenariosPage
            case .devices: devicesPage
            case .liveMessages: livePage
            case .log: logPage
            default: traffic
            }
        }
        .focusedSceneValue(
            \.requestMenu,
            capture.requestMenu(for: capture.page == .traffic ? inspected : nil, view: view)
        )
        .frame(minWidth: 960, minHeight: 560)
        .sheet(item: .constant(capture.traffic.held.first)) { held in
            popup(for: held)
                // A request can be held twice: before the server and with its answer.
                .id("\(held.id) \(held.atResponse)")
        }
        // A stopped request has to be answered now: the list of projects gives way to it.
        .onChange(of: capture.traffic.held.first?.id) { _, id in
            if id != nil {
                capture.showingProjects = false
                // What was typed in it stays for when it is opened again.
                endpoints.form = nil
                capture.pairing.showing = false
                capture.setup.showing = false
                capture.showingTransfer = false
            }
        }
        .modifier(PairingPresentation(capture: capture))
        .modifier(SetupPresentation(capture: capture))
        .modifier(TransferPresentation(capture: capture))
        .alert("Something went wrong", isPresented: alerts(\.problem), presenting: capture.problem) { _ in
            Button("OK") {}
        } message: { problem in
            Text(problem)
        }
        .alert("Device connected", isPresented: alerts(\.notice), presenting: capture.notice) { _ in
            Button("OK") {}
        } message: { notice in
            Text(notice)
        }
    }

    @ViewBuilder private var traffic: some View {
        let shown = view.shown(of: capture.traffic.rows)
        VStack(spacing: 0) {
            table(shown).frame(maxWidth: .infinity, maxHeight: .infinity)
            Divider()
            StatusBar(
                capture: capture,
                shown: view.filtering ? shown.count { !$0.method.isEmpty } : capture.traffic.requestCount
            )
        }
        .navigationTitle("Traffic")
        .navigationSubtitle(titled(subtitle))
        .toolbar { MainToolbar(capture: capture, view: view) }
        .searchable(text: $view.text, placement: .toolbar, prompt: "Filter")
        .inspector(isPresented: inspecting) {
            if let inspected, case let .refused(trusted) = inspected.outcome {
                RefusedHostView(
                    row: inspected,
                    trusted: trusted,
                    passThrough: { capture.passThrough(host: inspected.host) },
                    close: { view.selected = nil }
                )
                .inspectorColumnWidth(min: 380, ideal: 460, max: 720)
            } else if let inspected {
                InspectorView(
                    row: inspected,
                    load: { await capture.details(of: $0) },
                    close: { view.selected = nil },
                    actions: capture.projectActions,
                    revision: capture.revision,
                    breakpoints: capture.traffic.breakpoints,
                    setBreakpoint: { capture.setBreakpoint($0, enabled: $1) },
                    repeatRequest: capture.paused || inspected.request == nil
                        ? nil : { capture.repeatRequest(inspected) },
                    save: inspected.hasServerResponse ? { await capture.save(inspected) != nil } : nil,
                    createRule: inspected.request == nil
                        ? nil : { Task { await capture.createRule(from: inspected) } },
                    tab: $view.tab
                )
                .inspectorColumnWidth(min: 380, ideal: 460, max: 720)
            }
        }
    }

    private var savedEndpoints: some View {
        EndpointsView(
            model: endpoints,
            hasProject: capture.project != nil,
            reload: "\(capture.projectFolder?.path ?? "") \(capture.revision)",
            openProjects: { capture.showingProjects = true }
        )
        .onAppear {
            endpoints.actions = capture.endpointActions
            if let reveal = capture.reveal {
                endpoints.reveal = reveal
                capture.reveal = nil
            }
        }
        .navigationTitle("Saved endpoints")
        .navigationSubtitle(subtitleOfProject)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                MocksToggle(capture: capture)
                Button("Import…") { capture.showImport() }
                    .disabled(capture.project == nil)
                Button("New Endpoint…") { endpoints.open(.endpoint) }
                    .buttonStyle(.borderedProminent)
                    .disabled(capture.project == nil)
            }
        }
    }

    private var rulesPage: some View {
        RulesView(
            model: rules,
            hasProject: capture.project != nil,
            reload: "\(capture.projectFolder?.path ?? "") \(capture.revision)",
            samples: RuleSample.latest(of: capture.traffic.rows),
            openProjects: { capture.showingProjects = true }
        )
        .onAppear {
            rules.actions = capture.ruleActions
            if let reveal = capture.revealRule {
                rules.reveal = reveal
                capture.revealRule = nil
            }
        }
        .navigationTitle("Rules")
        .navigationSubtitle(subtitleOfProject)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                MocksToggle(capture: capture)
                Button("New Rule") { Task { await rules.add() } }
                    .buttonStyle(.borderedProminent)
                    .disabled(capture.project == nil)
            }
        }
    }

    private var scenariosPage: some View {
        ScenariosView(
            model: scenarios,
            folder: capture.projectFolder,
            active: capture.scenario,
            reload: "\(capture.projectFolder?.path ?? "") \(capture.revision)",
            openProjects: { capture.showingProjects = true }
        )
        .onAppear { scenarios.actions = capture.scenarioActions }
        .navigationTitle("Scenarios")
        .navigationSubtitle("Each column turns on several mocks at once")
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button("Turn Off Scenario") { capture.choose(scenario: nil) }
                    .disabled(capture.scenario == nil)
                Button("New Scenario") { Task { await scenarios.add() } }
                    .buttonStyle(.borderedProminent)
                    .disabled(capture.project == nil)
            }
        }
    }

    private var subtitleOfProject: Text {
        guard let project = capture.project else { return Text("No project") }
        return Text("\(project) project, saved automatically")
    }

    private func popup(for held: HeldRequest) -> some View {
        BreakpointPopup(
            held: held,
            device: capture.traffic.device(of: held.id),
            waiting: capture.traffic.waiting(besides: held.id).count,
            actions: capture.popupActions(for: held),
            stopsAtResponse: capture.traffic.breakpoints.contains(held.breakpoint.atResponse(true))
        )
    }

    /// The request whose details are open.
    private var inspected: TrafficRow? {
        view.selected.flatMap(capture.traffic.row)
    }

    private var inspecting: Binding<Bool> {
        Binding(get: { inspected != nil }, set: { if !$0 { view.selected = nil } })
    }

    @ViewBuilder private func table(_ shown: [TrafficRow]) -> some View {
        if capture.traffic.rows.isEmpty {
            ContentUnavailableView {
                VStack(spacing: 12) {
                    Image(.bowl)
                        .resizable()
                        .frame(width: 64, height: 64)
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    Text("Waiting for the first request")
                }
            } description: {
                Text("Connect a simulator or an emulator, then open your app.")
            } actions: {
                ConnectButton(capture: capture)
                    .buttonStyle(.borderedProminent)
            }
        } else {
            TrafficTable(
                rows: shown,
                breakpoints: capture.traffic.breakpoints,
                layout: view.layout,
                onLayout: { view.layout = $0 },
                onToggle: { capture.toggleBreakpoint($0) },
                onHost: { capture.hostAction($0) },
                selected: view.selected,
                onSelect: { view.selected = $0 },
                menu: { capture.requestMenu(for: $0, view: view) }
            )
            .overlay {
                if shown.isEmpty {
                    ContentUnavailableView("No request matches", systemImage: "line.3.horizontal.decrease.circle")
                }
            }
        }
    }

    private func titled(_ state: Text) -> Text {
        guard let project = capture.project else { return state }
        return Text("\(state) · \(Text(verbatim: project))")
    }

    private var subtitle: Text {
        guard let port = capture.listeningPort else { return Text("Not listening") }
        if capture.paused {
            return Text("Capture paused, traffic passes through")
        }
        let address = "127.0.0.1:\(port)"
        if capture.devices.isEmpty {
            return Text("Listening on \(address)")
        }
        return Text("Listening on \(address), ^[\(capture.devices.count) device](inflect: true)")
    }

    /// While the sheet that connects a device is open, it says these itself.
    private func alerts(_ message: ReferenceWritableKeyPath<Capture, String?>) -> Binding<Bool> {
        Binding(
            get: { !capture.pairing.showing && capture[keyPath: message] != nil },
            set: { if !$0, !capture.pairing.showing { capture[keyPath: message] = nil } }
        )
    }
}

extension MainView {
    private var devicesPage: some View {
        DevicesView(
            model: capture.roster,
            scenarios: capture.summary.scenarios,
            port: capture.listeningPort,
            paused: capture.paused,
            connect: { capture.pairing.showing = true },
            viewTraffic: showTraffic
        )
        // A device that was decided about, or a project that changed, changes what is shown.
        .task(id: "\(capture.projectFolder?.path ?? "") \(capture.revision) \(capture.pairing.decisions)") {
            await capture.roster.load()
        }
        .navigationTitle("Devices")
        .navigationSubtitle("Each device can have its own scenario and network")
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                ConnectButton(capture: capture)
            }
        }
    }

    private var livePage: some View {
        LiveView(model: capture.live)
            .navigationTitle("Live messages")
            .navigationSubtitle("WebSocket and SSE messages, one by one")
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    LiveToolbar(model: capture.live)
                }
            }
    }

    private var logPage: some View {
        @Bindable var log = capture.log
        return LogView(model: capture.log, export: capture.exportLog)
            .navigationTitle("Log")
            .navigationSubtitle("What the proxy did with each request, and why")
            .searchable(text: $log.search, prompt: "Search the log")
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    MocksToggle(capture: capture)
                }
            }
    }

    /// The traffic of one device: its name is what the rows of the table carry.
    private func showTraffic(of device: Device) {
        view.device = capture.traffic.name(of: device)
        capture.page = .traffic
    }
}

/// Whether the project answers, or everything goes to the server.
private struct MocksToggle: View {
    let capture: Capture

    var body: some View {
        Toggle("Mocks active", isOn: Binding(
            get: { capture.mocksActive },
            set: { capture.setMocksActive($0) }
        ))
        .toggleStyle(.checkbox)
        .help("With the mocks off, everything goes to the server")
    }
}

/// How many requests there are and how much of the project answers them.
private struct StatusBar: View {
    let capture: Capture
    /// How many requests the filters leave in the table.
    let shown: Int

    var body: some View {
        HStack {
            requests
            Spacer()
            let stopped = capture.traffic.held.count { !$0.gaveUp }
            if stopped > 0 {
                Text("^[\(stopped) request](inflect: true) stopped")
            }
            if capture.project != nil {
                if capture.mocksActive {
                    Text("^[\(Int(capture.summary.mocked)) mocked endpoint](inflect: true)")
                } else {
                    Text("Mocks off")
                }
            }
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 16)
        .frame(height: 28)
    }

    private var requests: Text {
        let count = capture.traffic.requestCount
        if count == 0 {
            return Text("No requests")
        }
        return shown < count ? Text("\(shown) of ^[\(count) request](inflect: true)") :
            Text("^[\(count) request](inflect: true)")
    }
}
