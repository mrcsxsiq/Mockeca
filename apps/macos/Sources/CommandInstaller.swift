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
        try change(asAdministrator: """
        /bin/mkdir -p \(Self.quoted(folder.path)) && \
        /bin/ln -sfn \(Self.quoted(command.path)) \(Self.quoted(link.path))
        """) {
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
        try change(asAdministrator: "/bin/rm -f \(Self.quoted(link.path))") {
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

    /// Does `work`, or `asAdministrator` when the folder belongs to root, which macOS asks the
    /// password for.
    private func change(asAdministrator command: String, _ work: () throws -> Void) throws {
        do {
            try work()
        } catch let error as CocoaError where error.code == .fileWriteNoPermission {
            var failure: NSDictionary?
            NSAppleScript(source: Self.script(running: command))?.executeAndReturnError(&failure)
            // -128: the user closed the password prompt.
            guard let failure, failure[NSAppleScript.errorNumber] as? Int != -128 else { return }
            let message = failure[NSAppleScript.errorMessage] as? String
            throw CocoaError(.fileWriteNoPermission, userInfo: [NSLocalizedDescriptionKey: message ?? ""])
        }
    }

    /// The word as a shell reads it, whatever is in it.
    static func quoted(_ word: String) -> String {
        "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }

    /// AppleScript that runs `command` as an administrator.
    static func script(running command: String) -> String {
        let escaped = command
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        return "do shell script \"\(escaped)\" with administrator privileges"
    }
}
