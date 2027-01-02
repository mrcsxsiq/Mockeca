import SwiftUI

struct Sidebar: View {
    let capture: Capture

    var body: some View {
        List(selection: Binding(
            get: { capture.page },
            set: { page in
                if let page, page.ready {
                    capture.page = page
                }
            }
        )) {
            ForEach(Page.allCases) { page in
                Label(page.title, systemImage: page.symbol)
                    .badge(badge(of: page))
                    .tag(page)
                    .selectionDisabled(!page.ready)
                    .disabled(!page.ready)
            }
        }
        .safeAreaInset(edge: .top) {
            ProjectMenu(capture: capture)
                .padding(.horizontal, 10)
                .padding(.top, 6)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(alignment: .leading, spacing: 10) {
                Divider()
                UnmatchedPicker(capture: capture)
                Divider()
                Toggle(isOn: Binding(get: { capture.savesAll }, set: { capture.savesAll = $0 })) {
                    Text("Save everything that passes")
                    Text(capture.savesAll ? "Secrets are hidden" : "Only what you save")
                }
                .toggleStyle(.checkbox)
                .disabled(capture.project == nil)
            }
            .padding(.horizontal, 14)
            .padding(.bottom, 12)
        }
    }

    private func badge(of page: Page) -> Text? {
        let count: Int
        switch page {
        case .traffic: return capture.paused ? Text("paused") : Text("live")
        case .endpoints: count = Int(capture.summary.endpoints)
        case .rules: count = Int(capture.summary.rules)
        case .scenarios: count = capture.summary.scenarios.count
        case .devices: count = capture.roster.devices.count
        case .liveMessages: count = capture.live.connections.count
        case .log: return errors(capture.log.errors)
        case .settings: return nil
        }
        return Text(count, format: .number)
    }

    private func errors(_ count: Int) -> Text? {
        count > 0 ? Text("^[\(count) error](inflect: true)").foregroundStyle(.red) : nil
    }
}

/// The open project, and how to open another.
private struct ProjectMenu: View {
    let capture: Capture

    var body: some View {
        @Bindable var capture = capture
        return Menu {
            ForEach(capture.projects.entries.prefix(8)) { entry in
                Toggle(isOn: Binding(
                    get: { capture.projectFolder?.path == entry.id },
                    set: { _ in capture.openProject(at: entry.folder) }
                )) {
                    Text(verbatim: entry.name)
                }
            }
            Divider()
            Button("All Projects…") { capture.showingProjects = true }
            Button("Open Project…") { capture.chooseProject() }
            Button("Close Project") { capture.closeProject() }
                .disabled(capture.project == nil)
        } label: {
            if let project = capture.project {
                Text(verbatim: project)
            } else {
                Text("No project")
            }
        }
        .controlSize(.large)
        .fontWeight(.semibold)
        .frame(maxWidth: .infinity, alignment: .leading)
        .disabled(capture.listeningPort == nil)
        // On the menu, and not on the window, which already shows the popup as a sheet.
        .sheet(isPresented: $capture.showingProjects) {
            ProjectsView(
                projects: capture.projects,
                open: capture.projectFolder,
                card: { await capture.card(of: $0) },
                choose: { capture.openProject(at: $0) },
                create: { await capture.create($0) },
                close: { capture.showingProjects = false }
            )
        }
    }
}

/// The choices of the unmatched policy as the picker has them: the status of the error is a
/// field of its own.
enum UnmatchedChoice: CaseIterable, Identifiable {
    case pass, error, drop, breakpoint

    /// The status of SPEC section 3 when the user typed none.
    static let defaultStatus: UInt16 = 501

    var id: Self {
        self
    }

    init(_ policy: UnmatchedPolicy) {
        switch policy {
        case .pass: self = .pass
        case .error: self = .error
        case .drop: self = .drop
        case .breakpoint: self = .breakpoint
        }
    }

    func policy(status: UInt16) -> UnmatchedPolicy {
        switch self {
        case .pass: .pass
        case .error: .error(status: status)
        case .drop: .drop
        case .breakpoint: .breakpoint
        }
    }

    var title: LocalizedStringKey {
        switch self {
        case .pass: "Pass through"
        case .error: "Return error"
        case .drop: "Drop connection"
        case .breakpoint: "Stop at breakpoint"
        }
    }

    var explanation: LocalizedStringKey {
        switch self {
        case .pass: "Goes to the real server, unchanged."
        case .error: "Nothing reaches the server. The app gets the error."
        case .drop: "The app gets a network error."
        case .breakpoint: "Opens the popup and waits for you to continue."
        }
    }
}

private struct UnmatchedPicker: View {
    let capture: Capture

    @State private var status = Int(UnmatchedChoice.defaultStatus)

    var body: some View {
        let choice = UnmatchedChoice(capture.summary.unmatched)
        VStack(alignment: .leading, spacing: 6) {
            Text("Unmatched requests").fontWeight(.semibold)
            Picker("Unmatched requests", selection: Binding(get: { choice }, set: { choose($0) })) {
                ForEach(UnmatchedChoice.allCases) { choice in
                    Text(choice.title).tag(choice)
                }
            }
            .labelsHidden()
            if choice == .error {
                LabeledContent("Error status") {
                    TextField("Error status", value: $status, format: .number.grouping(.never))
                        .labelsHidden()
                        .frame(width: 56)
                        .onSubmit { choose(.error) }
                }
            }
            explanation(of: choice)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        // While a scenario is active, its own policy is the one in force.
        .disabled(capture.scenario != nil || capture.listeningPort == nil)
        .onChange(of: capture.summary.unmatched, initial: true) { _, policy in
            if case let .error(current) = policy {
                status = Int(current)
            }
        }
    }

    private func explanation(of choice: UnmatchedChoice) -> Text {
        if let scenario = capture.scenario {
            return Text("Set by the scenario \(scenario).")
        }
        return Text(choice.explanation)
    }

    private func choose(_ choice: UnmatchedChoice) {
        if !(100 ... 599).contains(status) {
            status = Int(UnmatchedChoice.defaultStatus)
        }
        capture.setUnmatched(choice.policy(status: UInt16(status)))
    }
}
