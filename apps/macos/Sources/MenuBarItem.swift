import AppKit
import Observation

/// What the menu bar says of the capture.
struct MenuBarState: Equatable {
    var listening = false
    var paused = false
    /// Requests that wait at a breakpoint.
    var stopped = 0

    /// How many requests are stopped. Made as an attributed text, which is what counts it.
    var waiting: String {
        String(AttributedString(localized: "^[\(stopped) request](inflect: true) stopped").characters)
    }

    /// For VoiceOver: the icon says the same with its shape and its dot.
    var label: String {
        if stopped > 0 {
            return "Mockeca, " + waiting
        }
        return paused ? String(localized: "Mockeca, paused") : String(localized: "Mockeca, capturing")
    }

    /// Bowl with ladle while capturing, and without it while paused.
    var image: ImageResource {
        paused ? .menuBarPaused : .menuBarCapturing
    }
}

/// The icon of Mockeca in the menu bar, with a blue dot while a request is stopped (SPEC
/// section 6). It also has the notifications said, since it follows the same requests.
@MainActor
final class MenuBarItem: NSObject {
    private let capture: Capture
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    /// Over the icon, which takes the color of the menu bar and cannot have one of its own.
    private let dot = NSView(frame: NSRect(x: 0, y: 0, width: 6, height: 6))
    private let alerts = HeldAlerts(
        inFront: { NSApp.isActive },
        post: HeldNotifications.post,
        withdraw: HeldNotifications.withdraw
    )

    init(capture: Capture) {
        self.capture = capture
        super.init()
        dot.wantsLayer = true
        dot.layer?.cornerRadius = 3
        dot.layer?.backgroundColor = NSColor.systemBlue.cgColor
        item.button?.addSubview(dot)
        follow()
    }

    /// Shows the window, also when it was put away.
    static func showWindow() {
        NSApp.activate()
        for window in NSApp.windows where window.canBecomeMain {
            window.deminiaturize(nil)
            window.makeKeyAndOrderFront(nil)
        }
    }

    static func menu(for state: MenuBarState, target: AnyObject?) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        func add(_ title: String, _ action: Selector?, key: String = "") -> NSMenuItem {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: key)
            item.target = target
            return item
        }
        if state.stopped > 0 {
            add(state.waiting, nil).isEnabled = false
            menu.addItem(.separator())
        }
        _ = add(String(localized: "Show Mockeca"), #selector(show))
        let pause = state.paused ? String(localized: "Resume Capture") : String(localized: "Pause Capture")
        add(pause, #selector(togglePause)).isEnabled = state.listening
        menu.addItem(.separator())
        _ = add(String(localized: "Quit Mockeca"), #selector(quit), key: "q")
        return menu
    }

    /// Draws what there is, and again each time it changes.
    private func follow() {
        withObservationTracking {
            update()
        } onChange: { [weak self] in
            Task { @MainActor in self?.follow() }
        }
    }

    private func update() {
        let state = MenuBarState(
            listening: capture.listeningPort != nil,
            paused: capture.paused,
            stopped: capture.traffic.held.count { !$0.gaveUp }
        )
        if let button = item.button {
            button.image = NSImage(resource: state.image)
            button.setAccessibilityLabel(state.label)
            // At the top right corner, whichever way the button counts.
            let top = button.isFlipped ? 3 : button.bounds.height - 9
            dot.setFrameOrigin(NSPoint(x: button.bounds.width - 8, y: top))
        }
        dot.isHidden = state.stopped == 0
        item.menu = Self.menu(for: state, target: self)
        alerts.update(capture.traffic.held)
    }

    @objc private func show() {
        Self.showWindow()
    }

    @objc private func togglePause() {
        capture.setPaused(!capture.paused)
    }

    @objc private func quit() {
        NSApp.terminate(nil)
    }
}
