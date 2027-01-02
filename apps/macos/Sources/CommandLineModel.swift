import Foundation
import Observation

/// The Command line tab of the Settings window (screen 29).
@MainActor @Observable
final class CommandLineModel {
    private let installer: CommandInstaller

    private(set) var state: CommandInstaller.State
    private(set) var problem: String?
    var scenario: String?
    var unmatched = CommandUnmatched.error
    var report = true

    init(installer: CommandInstaller = CommandInstaller()) {
        self.installer = installer
        state = installer.state
    }

    func reload() {
        state = installer.state
    }

    func install() {
        change { try installer.install() }
    }

    func remove() {
        change { try installer.remove() }
    }

    /// The lines for a project, with what is chosen. A scenario it does not have is none.
    func lines(project: String?, scenarios: [String]) -> CommandLineText {
        CommandLineText(
            project: project ?? "MyApp.mockeca",
            scenario: scenario.flatMap { scenarios.contains($0) ? $0 : nil },
            unmatched: unmatched,
            report: report
        )
    }

    private func change(_ work: () throws -> Void) {
        do {
            try work()
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
        reload()
    }
}
