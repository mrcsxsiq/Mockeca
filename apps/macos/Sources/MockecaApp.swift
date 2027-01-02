import SwiftUI
import UserNotifications

struct MockecaApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        Window("Mockeca", id: "main") {
            MainView(capture: delegate.capture)
        }
        .defaultSize(width: 1440, height: 800)
        .commands {
            CommandGroup(after: .appInfo) {
                Button("Set Up This Mac…") {
                    MenuBarItem.showWindow()
                    Task { await delegate.capture.setup.open() }
                }
                .disabled(delegate.capture.listeningPort == nil)
            }
            CommandGroup(after: .newItem) {
                Button("All Projects…") { delegate.capture.showingProjects = true }
                    .keyboardShortcut("o", modifiers: [.command, .shift])
                    .disabled(delegate.capture.listeningPort == nil)
                Button("Open Project…") { delegate.capture.chooseProject() }
                    .keyboardShortcut("o")
                    .disabled(delegate.capture.listeningPort == nil)
                Button("Close Project") { delegate.capture.closeProject() }
                    .disabled(delegate.capture.project == nil)
                Button("Import…") {
                    MenuBarItem.showWindow()
                    delegate.capture.showImport()
                }
                .keyboardShortcut("i", modifiers: [.command, .shift])
                .disabled(delegate.capture.project == nil)
                Button("Export…") {
                    MenuBarItem.showWindow()
                    delegate.capture.showExport()
                }
                .keyboardShortcut("e", modifiers: [.command, .shift])
                .disabled(delegate.capture.project == nil)
            }
            SidebarCommands()
            CaptureCommands(capture: delegate.capture)
            RequestCommands()
            HelpCommands()
        }

        Settings {
            SettingsView(capture: delegate.capture)
        }
    }
}

private struct CaptureCommands: Commands {
    let capture: Capture

    var body: some Commands {
        CommandMenu("Capture") {
            Button(capture.paused ? "Resume Capture" : "Pause Capture") { capture.setPaused(!capture.paused) }
                .keyboardShortcut("p", modifiers: [.command, .shift])
                .disabled(capture.listeningPort == nil)
            Button("Clear") { capture.clear() }
                .keyboardShortcut("k")
                .disabled(capture.traffic.rows.isEmpty)
            Divider()
            Toggle("Mocks Active", isOn: Binding(get: { capture.mocksActive }, set: { capture.setMocksActive($0) }))
            Toggle(
                "Breakpoints Active",
                isOn: Binding(get: { capture.breakpointsActive }, set: { capture.setBreakpointsActive($0) })
            )
            ScenarioPicker(capture: capture)
            Divider()
            Button("Connect Device…") {
                MenuBarItem.showWindow()
                capture.pairing.showing = true
            }
            .disabled(capture.listeningPort == nil)
            Button("Disconnect All") { capture.disconnect() }
                .disabled(capture.devices.isEmpty || capture.connecting)
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let capture = Capture()
    private var menuBar: MenuBarItem?

    func applicationDidFinishLaunching(_: Notification) {
        // Tests launch the app too, and must not touch the Keychain or the network.
        let testing = ProcessInfo.processInfo.environment.keys.contains { $0.hasPrefix("XCTest") }
        if !testing {
            UNUserNotificationCenter.current().delegate = self
            menuBar = MenuBarItem(capture: capture)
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

extension AppDelegate: UNUserNotificationCenterDelegate {
    /// A notification was clicked: the request it tells of is in the window.
    nonisolated func userNotificationCenter(
        _: UNUserNotificationCenter,
        didReceive _: UNNotificationResponse
    ) async {
        await MenuBarItem.showWindow()
    }
}
