/// What `--unmatched` takes.
enum CommandUnmatched: String, CaseIterable {
    case pass, error, drop
}

/// The lines that the Command line tab builds for a project.
struct CommandLineText {
    /// The name of the folder of the project, such as `MyApp.mockeca`.
    var project: String
    var scenario: String?
    var unmatched = CommandUnmatched.error
    var report = true

    var command: String {
        var parts = ["mockeca run \(Self.word(project))"]
        if let scenario {
            parts.append("--scenario \(Self.word(scenario))")
        }
        parts.append("--unmatched \(unmatched.rawValue)")
        if report {
            parts.append("--report mockeca.json")
        }
        return parts.joined(separator: " \\\n  ")
    }

    /// Steps of a GitHub Actions job that tests an app on a simulator against the mocks.
    var workflow: String {
        let name = String(project.split(separator: ".").first ?? "MyApp")
        var run = "mockeca run \(Self.word(project))"
        if let scenario {
            run += " --scenario \(Self.word(scenario))"
        }
        let written = report ? " --report mockeca.json" : ""
        var steps = """
        - name: Start the mocks
          run: |
            xcrun simctl bootstatus "iPhone 17" -b
            \(run) \\
              --unmatched \(unmatched.rawValue)\(written) \\
              --simulator --new-certificate ca.pem &
        - name: App tests
          run: |
            xcodebuild test -scheme \(Self.word(name)) \\
              -destination 'platform=iOS Simulator,name=iPhone 17'
        """
        if report {
            steps += """

            - name: Write the report
              if: always()
              run: pkill -INT -f "mockeca run" && sleep 2
            """
        }
        return steps
    }

    /// A word as a shell reads it, left bare when nothing in it asks for quotes.
    static func word(_ text: String) -> String {
        let bare = !text.isEmpty && text.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || "._-".contains($0)) }
        if bare {
            return text
        }
        if !text.contains(where: { "\"$`\\!".contains($0) }) {
            return "\"\(text)\""
        }
        return CommandInstaller.quoted(text)
    }
}
