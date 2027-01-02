// Opens a build of the app, says how long its window takes to show and how much memory it uses
// when idle, then closes it (PLAN, "Targets"):
// swift scripts/measure-app.swift path/to/Mockeca.app
//
// The first launch of a Mac creates the certificate of Mockeca in the Keychain.
import AppKit

guard CommandLine.arguments.count == 2 else {
    print("usage: swift scripts/measure-app.swift path/to/Mockeca.app")
    exit(2)
}

guard NSRunningApplication.runningApplications(withBundleIdentifier: "app.mockeca").isEmpty else {
    print("Quit Mockeca first")
    exit(2)
}

let configuration = NSWorkspace.OpenConfiguration()
configuration.activates = false
let start = Date()
var app: NSRunningApplication?
NSWorkspace.shared.openApplication(
    at: URL(fileURLWithPath: CommandLine.arguments[1]),
    configuration: configuration
) { running, _ in app = running }

func wait(_ seconds: TimeInterval) {
    RunLoop.main.run(until: Date().addingTimeInterval(seconds))
}

/// A window of some size, which the item of the menu bar is not.
func showsAWindow(_ pid: pid_t) -> Bool {
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    return windows.contains { window in
        let bounds = window[kCGWindowBounds as String] as? [String: CGFloat]
        return window[kCGWindowOwnerPID as String] as? pid_t == pid && (bounds?["Height"] ?? 0) > 200
    }
}

var shown: TimeInterval?
while shown == nil, Date().timeIntervalSince(start) < 20 {
    wait(0.01)
    if let pid = app?.processIdentifier, showsAWindow(pid) {
        shown = Date().timeIntervalSince(start)
    }
}

guard let app, let shown else {
    print("no window after 20 s")
    app?.forceTerminate()
    exit(1)
}

print(String(format: "window after %.2f s", shown))

wait(20)
let footprint = Process()
footprint.executableURL = URL(fileURLWithPath: "/usr/bin/footprint")
footprint.arguments = ["\(app.processIdentifier)"]
let output = Pipe()
footprint.standardOutput = output
try footprint.run()
let report = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
footprint.waitUntilExit()
for line in report.split(separator: "\n") where line.contains("Footprint:") {
    print("idle", line.split(separator: " ").drop { $0 != "Footprint:" }.prefix(3).joined(separator: " "))
}

// The sheet of the first run keeps a polite quit from being answered.
app.forceTerminate()
while !app.isTerminated {
    wait(0.05)
}
