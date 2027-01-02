import SwiftUI

/// The pages of the project that the app opens in the browser.
enum ProjectPages {
    static let guide = URL(string: "https://github.com/mrcsxsiq/Mockeca/blob/main/docs/GUIDE.md")!
    static let newIssue = URL(string: "https://github.com/mrcsxsiq/Mockeca/issues/new/choose")!
}

/// The Help menu.
struct HelpCommands: Commands {
    var body: some Commands {
        CommandGroup(replacing: .help) {
            Button("Mockeca Help") { NSWorkspace.shared.open(ProjectPages.guide) }
                .keyboardShortcut("?")
            // Nothing is sent from the Mac: the person writes what they want to tell.
            Button("Report a Problem…") { NSWorkspace.shared.open(ProjectPages.newIssue) }
        }
    }
}
