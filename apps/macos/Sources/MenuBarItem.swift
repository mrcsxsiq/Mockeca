import AppKit
import Observation
import SwiftUI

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
/// section 6). A click opens the panel (screen 39), and a right click the menu. It also has
/// the notifications said, since it follows the same requests.
@MainActor
final class MenuBarItem: NSObject {
    private let capture: Capture
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    /// Over the icon, which takes the color of the menu bar and cannot have one of its own.
    private let dot = NSView(frame: NSRect(x: 0, y: 0, width: 6, height: 6))
    private let panel = NSPopover()
    private let model = PanelModel()
    /// Puts the panel away at a click in another app.
    private var outside: Any?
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
        item.button?.target = self
        item.button?.action = #selector(clicked)
        item.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])
        model.actions = capture.panelActions
        panel.behavior = .transient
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
        let state = state
        if let button = item.button {
            button.image = NSImage(resource: state.image)
            button.setAccessibilityLabel(state.label)
            // At the top right corner, whichever way the button counts.
            let top = button.isFlipped ? 3 : button.bounds.height - 9
            dot.setFrameOrigin(NSPoint(x: button.bounds.width - 8, y: top))
        }
        dot.isHidden = state.stopped == 0
        alerts.update(capture.traffic.held)
    }

    private var state: MenuBarState {
        MenuBarState(
            listening: capture.listeningPort != nil,
            paused: capture.paused,
            stopped: capture.traffic.held.count { !$0.gaveUp }
        )
    }

    @objc private func clicked() {
        guard let button = item.button else { return }
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true {
            close()
            let below = NSPoint(x: 0, y: button.bounds.height + 4)
            Self.menu(for: state, target: self).popUp(positioning: nil, at: below, in: button)
        } else if panel.isShown {
            close()
        } else {
            open(from: button)
        }
    }

    private func open(from button: NSStatusBarButton) {
        // Made again each time, so that it reads what there is now.
        let view = MenuBarPanel(capture: capture, model: model) { [weak self] in
            self?.close()
            Self.showWindow()
        }
        let controller = NSHostingController(rootView: view)
        controller.sizingOptions = .preferredContentSize
        panel.contentViewController = controller
        panel.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        // Keys go to the panel, without the window of the app coming to the front.
        panel.contentViewController?.view.window?.makeKey()
        outside = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            Task { @MainActor in self?.close() }
        }
    }

    private func close() {
        panel.performClose(nil)
        if let outside {
            NSEvent.removeMonitor(outside)
        }
        outside = nil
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
