import AppKit
import SwiftUI

/// The menu of a row, and the delete key.
extension TrafficTableController {
    func addRowMenu() {
        let menu = NSMenu()
        menu.delegate = self
        menu.autoenablesItems = false
        table.menu = menu
        (table as? RequestsTableView)?.onDelete = { [weak self] index in
            guard let self, rows.indices.contains(index) else { return }
            self.menu(rows[index]).run(.remove)
        }
    }

    func fill(_ menu: NSMenu, row index: Int) {
        menu.removeAllItems()
        guard rows.indices.contains(index) else { return }
        let actions = self.menu(rows[index])
        for action in RequestAction.allCases {
            if RequestAction.afterLine.contains(action) {
                menu.addItem(.separator())
            }
            let item = NSMenuItem(title: action.title, action: #selector(menuChosen), keyEquivalent: "")
            // A menu shows the delete key as the backspace character.
            item.keyEquivalent = action == .remove ? "\u{8}" : action.key.map { String($0.character) } ?? ""
            item.keyEquivalentModifierMask = action == .remove ? [] : .command
            item.target = self
            item.isEnabled = actions.allows(action)
            item.state = actions.checks(action) ? .on : .off
            item.representedObject = MenuChoice(action: action, menu: actions)
            menu.addItem(item)
        }
    }

    @objc func menuChosen(_ item: NSMenuItem) {
        guard let choice = item.representedObject as? MenuChoice else { return }
        choice.menu.run(choice.action)
    }
}

/// An item keeps the row it was built for, whatever arrives while the menu is open.
private final class MenuChoice {
    let action: RequestAction
    let menu: RequestMenu

    init(action: RequestAction, menu: RequestMenu) {
        self.action = action
        self.menu = menu
    }
}
