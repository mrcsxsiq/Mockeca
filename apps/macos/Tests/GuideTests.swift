import Foundation
@testable import Mockeca
import Testing

struct GuideTests {
    private let repository = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .appending(path: "../../..")
        .standardizedFileURL

    /// Each kind of device the sheet connects has its section in the guide.
    @Test(arguments: ["iPhone", "Android phone", "iOS Simulator", "Android Emulator"])
    func theGuideSaysHowToConnect(device: String) throws {
        let guide = try String(contentsOf: repository.appending(path: "docs/GUIDE.md"), encoding: .utf8)

        #expect(guide.contains("\n### \(device)\n"))
    }

    @Test func theKindsOfDeviceAreThoseOfTheSheet() {
        #expect(ConnectTab.allCases.count == 4)
    }

    @Test func theHelpOpensPagesOfTheProject() {
        for page in [ProjectPages.guide, ProjectPages.newIssue] {
            #expect(page.absoluteString.hasPrefix("https://github.com/mrcsxsiq/Mockeca/"))
        }
    }
}
