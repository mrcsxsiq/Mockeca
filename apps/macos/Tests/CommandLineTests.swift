import Foundation
@testable import Mockeca
import SwiftUI
import Testing

/// A folder with a command and the two places a link to it goes, for one test.
private final class Folder {
    let root = FileManager.default.temporaryDirectory.appending(path: "mockeca-\(UUID().uuidString)")

    init() throws {
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    deinit {
        try? FileManager.default.removeItem(at: root)
    }

    var installer: CommandInstaller {
        CommandInstaller(
            command: root.appending(path: "Mockeca.app/Contents/Helpers/mockeca"),
            link: root.appending(path: "local/bin/mockeca"),
            brewLink: root.appending(path: "brew/mockeca")
        )
    }

    func link(at link: URL, to target: String) throws {
        try FileManager.default.createDirectory(at: link.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(atPath: link.path, withDestinationPath: target)
    }
}

struct CommandInstallerTests {
    private let folder: Folder

    init() throws {
        folder = try Folder()
    }

    @Test func installingLinksTheCommandAndRemovingTakesTheLinkAway() throws {
        let installer = folder.installer
        #expect(installer.state == .missing)

        try installer.install()
        #expect(installer.state == .installed(installer.link))

        try installer.remove()
        #expect(installer.state == .missing)
    }

    @Test func aLinkToAnAppThatMovedIsReplaced() throws {
        let installer = folder.installer
        try folder.link(at: installer.link, to: "/Old/Mockeca.app/Contents/Helpers/mockeca")
        #expect(installer.state == .missing)

        try installer.install()

        #expect(installer.state == .installed(installer.link))
    }

    @Test func whatIsSomeoneElsesIsLeftAlone() throws {
        let installer = folder.installer
        try folder.link(at: installer.link, to: "/usr/bin/true")
        #expect(installer.state == .taken(installer.link))

        try installer.install()
        try installer.remove()

        let target = try FileManager.default.destinationOfSymbolicLink(atPath: installer.link.path)
        #expect(target == "/usr/bin/true")
    }

    @Test func theLinkOfHomebrewIsSaid() throws {
        let installer = folder.installer
        try folder.link(at: installer.brewLink, to: installer.command.path)

        #expect(installer.state == .homebrew(installer.brewLink))
    }

    @Test(arguments: ["/Volumes/Mockeca", "/private/var/folders/x/AppTranslocation/1/d"])
    func anAppThatWillNotStayIsNotLinked(path: String) {
        var installer = folder.installer
        installer.command = URL(filePath: path).appending(path: "Mockeca.app/Contents/Helpers/mockeca")

        #expect(installer.state == .mustMove)
    }

    @Test func aWordForTheShellKeepsWhatIsInIt() {
        #expect(CommandInstaller.quoted("it's \"here\"") == #"'it'\''s "here"'"#)
    }

    /// Compiled, never run: running it asks for the password.
    @Test func theScriptOfAnAdministratorIsValid() throws {
        let script = try #require(NSAppleScript(source: CommandInstaller.privileged))
        var failure: NSDictionary?

        let compiled = script.compileAndReturnError(&failure)

        #expect(compiled, "\(failure ?? [:])")
    }

    /// The way the privileged script is called, on one that asks for nothing.
    @Test func pathsReachTheScriptAsTheyAre() throws {
        let script = try #require(NSAppleScript(source: """
        on joined(theFirst, theSecond)
            return theFirst & "|" & quoted form of theSecond
        end joined
        """))
        let path = #"/tmp/a "b" \c $(touch nothing)"#

        let result = CommandInstaller.call("joined", of: script, with: [path, "it's"])

        #expect(result.failure == nil)
        #expect(result.answer == path + #"|'it'\''s'"#)
    }
}

@MainActor
struct CommandLineTextTests {
    @Test func theCommandSaysWhatWasChosen() {
        var text = CommandLineText(project: "CornerMarket.mockeca", scenario: "Everything down")

        #expect(text.command == """
        mockeca run CornerMarket.mockeca \\
          --scenario "Everything down" \\
          --unmatched error \\
          --report mockeca.json
        """)

        text.scenario = nil
        text.unmatched = .pass
        text.report = false
        #expect(text.command == "mockeca run CornerMarket.mockeca \\\n  --unmatched pass")
    }

    @Test func theStepsOfATestGoThroughTheMocks() {
        let text = CommandLineText(project: "CornerMarket.mockeca", scenario: "New user")

        #expect(text.workflow == """
        - name: Start the mocks
          run: |
            xcrun simctl bootstatus "iPhone 17" -b
            mockeca run CornerMarket.mockeca --scenario "New user" \\
              --unmatched error --report mockeca.json \\
              --simulator --new-certificate ca.pem &
        - name: App tests
          run: |
            xcodebuild test -scheme CornerMarket \\
              -destination 'platform=iOS Simulator,name=iPhone 17'
        - name: Write the report
          if: always()
          run: pkill -INT -f "mockeca run" && sleep 2
        """)
    }

    @Test func aNameTheShellWouldReadIsQuoted() {
        #expect(CommandLineText.word("My App.mockeca") == "\"My App.mockeca\"")
        #expect(CommandLineText.word("Pay $5") == "'Pay $5'")
        #expect(CommandLineText.word("") == "\"\"")
    }

    @Test func aScenarioThatTheProjectDoesNotHaveIsNone() {
        let model = CommandLineModel()
        model.scenario = "Gone"

        #expect(model.lines(project: "A.mockeca", scenarios: ["New user"]).scenario == nil)
        #expect(model.lines(project: nil, scenarios: []).project == "MyApp.mockeca")
    }

    @Test func theTabLaysOut() {
        let view = CommandLineSettingsView(
            model: CommandLineModel(),
            project: "CornerMarket.mockeca",
            scenarios: ["New user"]
        )
        let hosted = NSHostingView(rootView: view.frame(width: 640))

        #expect(hosted.fittingSize.width == 640)
        #expect(hosted.fittingSize.height > 300)
    }

    @Test func theAppCarriesTheCommand() {
        let command = CommandInstaller().command

        #expect(FileManager.default.isExecutableFile(atPath: command.path))
    }
}
