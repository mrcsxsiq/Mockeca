import Foundation

/// The engine starts the app like this to watch over the settings it changes: if the app dies,
/// the helper puts them back.
let arguments = CommandLine.arguments
if arguments.count == 3, arguments[1] == "restore-helper" {
    restoreHelper(file: arguments[2])
} else {
    MockecaApp.main()
}
