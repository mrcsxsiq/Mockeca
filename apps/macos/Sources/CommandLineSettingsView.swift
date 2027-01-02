import AppKit
import SwiftUI

/// The Command line tab of the Settings window (screen 29).
struct CommandLineSettingsView: View {
    @Bindable var model: CommandLineModel
    /// The folder name of the open project, and its scenarios.
    let project: String?
    let scenarios: [String]

    var body: some View {
        let lines = model.lines(project: project, scenarios: scenarios)
        VStack(alignment: .leading, spacing: 10) {
            installation
            if let problem = model.problem {
                Text(problem)
                    .font(.callout)
                    .foregroundStyle(.red)
            }
            heading("Build a command")
            choices
            snippet(lines.command)
            heading("In automated tests, with GitHub Actions")
            snippet(lines.workflow)
            Text("The report lists unmatched requests and mocks that no test used.")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        .padding(24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .onAppear { model.reload() }
    }

    private var installation: some View {
        HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 2) {
                Text("mockeca command")
                    .font(.headline)
                status
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            switch model.state {
            case .missing:
                Button("Install") { model.install() }
                    .buttonStyle(.borderedProminent)
            case .installed:
                Button("Remove") { model.remove() }
            case .homebrew, .taken, .mustMove:
                EmptyView()
            }
        }
    }

    private var status: Text {
        switch model.state {
        case .missing: Text("Runs the mocks without opening the window, in the terminal or in CI.")
        case let .installed(link): Text("Installed at \(link.path)")
        case let .homebrew(link): Text("Installed by Homebrew at \(link.path)")
        case let .taken(link): Text("Something else is at \(link.path). Move it away to install the command.")
        case .mustMove: Text("Move Mockeca to the Applications folder to install the command.")
        }
    }

    private var choices: some View {
        HStack(spacing: 8) {
            Picker(selection: $model.scenario) {
                Text("No scenario").tag(String?.none)
                ForEach(scenarios, id: \.self) { name in
                    Text(verbatim: name).tag(String?.some(name))
                }
            } label: {
                Text("Scenario")
            }
            .labelsHidden()
            Picker(selection: $model.unmatched) {
                Text("Unmatched: send to server").tag(CommandUnmatched.pass)
                Text("Unmatched: return error").tag(CommandUnmatched.error)
                Text("Unmatched: drop").tag(CommandUnmatched.drop)
            } label: {
                Text("Unmatched requests")
            }
            .labelsHidden()
            Toggle("Generate report", isOn: $model.report)
        }
        .fixedSize()
        .disabled(project == nil)
    }

    private func heading(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.top, 8)
    }

    private func snippet(_ text: String) -> some View {
        HStack(alignment: .top) {
            ScrollView(.horizontal) {
                Text(verbatim: text)
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
                    .padding(.vertical, 2)
            }
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        }
        .padding(12)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
    }
}
