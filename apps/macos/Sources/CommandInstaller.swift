import Carbon
import Foundation

/// Puts the `mockeca` command of the app where a terminal finds it, as a link to it.
struct CommandInstaller {
    enum State: Equatable {
        case missing
        case installed(URL)
        case homebrew(URL)
        /// Something that is not Mockeca's is where the link would go.
        case taken(URL)
        /// The app runs from a disk image, or from the copy macOS makes of a downloaded one: a
        /// link to it would break.
        case mustMove
    }

    /// What runs as an administrator. The paths come in as arguments and are never part of it.
    static func privilegedScript() -> NSAppleScript? {
        NSAppleScript(source: """
        on linkcommand(theCommand, theLink, theFolder)
            set theWork to "/bin/mkdir -p " & quoted form of theFolder
            set theWork to theWork & " && /bin/ln -sfn " & quoted form of theCommand & " " & quoted form of theLink
            do shell script theWork with administrator privileges
        end linkcommand

        on unlinkcommand(theLink)
            do shell script "/bin/rm -f " & quoted form of theLink with administrator privileges
        end unlinkcommand
        """)
    }

    /// The command inside the app.
    var command = Bundle.main.bundleURL.appending(path: "Contents/Helpers/mockeca")
    var link = URL(filePath: "/usr/local/bin/mockeca")
    /// Where Homebrew links it.
    var brewLink = URL(filePath: "/opt/homebrew/bin/mockeca")

    var state: State {
        if target(of: brewLink) == command.path {
            return .homebrew(brewLink)
        }
        if target(of: link) == command.path {
            return .installed(link)
        }
        if command.path.hasPrefix("/Volumes/") || command.path.contains("/AppTranslocation/") {
            return .mustMove
        }
        return isSomeoneElses(link) ? .taken(link) : .missing
    }

    func install() throws {
        guard state == .missing else { return }
        let folder = link.deletingLastPathComponent()
        try change(asAdministrator: "linkcommand", with: [command.path, link.path, folder.path]) {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            // A link left by a copy of the app that moved.
            if target(of: link) != nil {
                try FileManager.default.removeItem(at: link)
            }
            try FileManager.default.createSymbolicLink(atPath: link.path, withDestinationPath: command.path)
        }
    }

    func remove() throws {
        guard state == .installed(link) else { return }
        try change(asAdministrator: "unlinkcommand", with: [link.path]) {
            try FileManager.default.removeItem(at: link)
        }
    }

    /// Where a link points to; nil for what is not a link.
    private func target(of link: URL) -> String? {
        try? FileManager.default.destinationOfSymbolicLink(atPath: link.path)
    }

    private func isSomeoneElses(_ link: URL) -> Bool {
        guard let target = target(of: link) else {
            return FileManager.default.fileExists(atPath: link.path)
        }
        return !target.hasSuffix("/Mockeca.app/Contents/Helpers/mockeca")
    }

    /// Does `work`, or calls `handler` when the folder belongs to root, which macOS asks the
    /// password for.
    private func change(
        asAdministrator handler: String,
        with arguments: [String],
        _ work: () throws -> Void
    ) throws {
        do {
            try work()
        } catch let error as CocoaError where error.code == .fileWriteNoPermission {
            let failure = Self.privilegedScript().flatMap { Self.call(handler, of: $0, with: arguments).failure }
            // -128: the user closed the password prompt.
            guard let failure, failure[NSAppleScript.errorNumber] as? Int != -128 else { return }
            let message = failure[NSAppleScript.errorMessage] as? String
            throw CocoaError(.fileWriteNoPermission, userInfo: [NSLocalizedDescriptionKey: message ?? ""])
        }
    }

    /// Calls a handler of `script`, whose name is in lower case, and says what it returned or
    /// what went wrong.
    static func call(
        _ handler: String,
        of script: NSAppleScript,
        with arguments: [String]
    ) -> (answer: String?, failure: NSDictionary?) {
        let event = NSAppleEventDescriptor(
            eventClass: AEEventClass(kASAppleScriptSuite),
            eventID: AEEventID(kASSubroutineEvent),
            targetDescriptor: nil,
            returnID: AEReturnID(kAutoGenerateReturnID),
            transactionID: AETransactionID(kAnyTransactionID)
        )
        event.setDescriptor(NSAppleEventDescriptor(string: handler), forKeyword: AEKeyword(keyASSubroutineName))
        let list = NSAppleEventDescriptor.list()
        for (place, argument) in arguments.enumerated() {
            list.insert(NSAppleEventDescriptor(string: argument), at: place + 1)
        }
        event.setDescriptor(list, forKeyword: AEKeyword(keyDirectObject))
        var failure: NSDictionary?
        let answer = script.executeAppleEvent(event, error: &failure)
        return (failure == nil ? answer.stringValue : nil, failure)
    }

    /// The word as a shell reads it, whatever is in it.
    static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
