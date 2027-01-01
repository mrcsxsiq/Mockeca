import SwiftUI

struct MockecaApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        Window("Mockeca", id: "main") {
            MainView(capture: delegate.capture)
        }
        .defaultSize(width: 1440, height: 800)
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let capture = Capture()

    func applicationDidFinishLaunching(_: Notification) {
        // Tests launch the app too, and must not touch the Keychain or the network.
        let testing = ProcessInfo.processInfo.environment.keys.contains { $0.hasPrefix("XCTest") }
        if !testing {
            capture.start()
        }
    }

    func applicationWillTerminate(_: Notification) {
        capture.stop()
    }

    /// With no window there is nothing to show that devices are still connected.
    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool {
        true
    }
}
