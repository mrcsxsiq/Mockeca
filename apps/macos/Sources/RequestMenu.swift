import SwiftUI

/// What can be done with a request: the same list in the menu of its row and in the Request menu.
enum RequestAction: CaseIterable {
    case save, saveAndEdit, mock, stopAtRequest, stopAtResponse, createRule, repeatRequest, copyCurl, remove

    /// Those that come after a line.
    static let afterLine: Set<RequestAction> = [.mock, .copyCurl]

    var title: String {
        switch self {
        case .save: String(localized: "Save request and response")
        case .saveAndEdit: String(localized: "Save and edit")
        case .mock: String(localized: "Mock this response")
        case .stopAtRequest: String(localized: "Stop at request")
        case .stopAtResponse: String(localized: "Stop at response")
        case .createRule: String(localized: "Create rule from this one")
        case .repeatRequest: String(localized: "Repeat request")
        case .copyCurl: String(localized: "Copy as cURL")
        case .remove: String(localized: "Remove from list")
        }
    }

    /// Typed with Command, but for removing, which is the delete key alone.
    var key: KeyEquivalent? {
        switch self {
        case .save: "s"
        case .saveAndEdit: "e"
        case .mock: "m"
        case .stopAtRequest: "b"
        case .repeatRequest: "r"
        case .remove: .delete
        case .stopAtResponse, .createRule, .copyCurl: nil
        }
    }
}

/// The actions on one request, or on none.
struct RequestMenu {
    var row: TrafficRow?
    var sides = StopSides()
    var paused = false
    var perform: @MainActor (RequestAction, TrafficRow) -> Void = { _, _ in }

    func allows(_ action: RequestAction) -> Bool {
        guard let row else { return false }
        return switch action {
        // Only what the server sent is recorded.
        case .save, .saveAndEdit: row.hasServerResponse
        // This comes with the screen of the rules.
        case .createRule: false
        case .mock: row.hasResponse
        case .stopAtRequest, .stopAtResponse: row.breakpoint != nil
        // Paused traffic is not seen, and neither would the repeated request be.
        case .repeatRequest: row.request != nil && !paused
        case .copyCurl: row.request != nil
        case .remove: true
        }
    }

    func checks(_ action: RequestAction) -> Bool {
        (action == .stopAtRequest && sides.request) || (action == .stopAtResponse && sides.response)
    }

    @MainActor
    func run(_ action: RequestAction) {
        guard let row, allows(action) else { return }
        perform(action, row)
    }
}

extension TrafficRow {
    /// Whether the app has all of an answer that the server sent.
    var hasServerResponse: Bool {
        if case .answered = outcome {
            return request != nil && duration != nil
        }
        return false
    }

    /// Whether the app has all of an answer, to make a mock of.
    var hasResponse: Bool {
        guard request != nil, duration != nil else { return false }
        return switch outcome {
        case .answered, .mocked: true
        default: false
        }
    }

    /// The name of a mock made of it.
    var mockName: String {
        String(localized: "Copy of \(timeText)")
    }
}

extension FocusedValues {
    /// The actions on the selected request of the front window.
    @Entry var requestMenu: RequestMenu?
}

/// The same actions in the menu bar, which is how the keyboard reaches them.
struct RequestCommands: Commands {
    @FocusedValue(\.requestMenu) private var menu

    var body: some Commands {
        CommandMenu("Request") {
            ForEach(RequestAction.allCases, id: \.self) { action in
                if RequestAction.afterLine.contains(action) {
                    Divider()
                }
                item(action)
                    .disabled(menu?.allows(action) != true)
            }
        }
    }

    @ViewBuilder private func item(_ action: RequestAction) -> some View {
        // The delete key alone stays with the table: here it would be taken from every text field.
        let shortcut = action == .remove ? nil : action.key.map { KeyboardShortcut($0) }
        if action == .stopAtRequest || action == .stopAtResponse {
            Toggle(action.title, isOn: Binding(
                get: { menu?.checks(action) == true },
                set: { _ in menu?.run(action) }
            ))
            .keyboardShortcut(shortcut)
        } else {
            Button(action.title) { menu?.run(action) }
                .keyboardShortcut(shortcut)
        }
    }
}
