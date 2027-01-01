import AppKit

extension TrafficColumn {
    var identifier: NSUserInterfaceItemIdentifier {
        NSUserInterfaceItemIdentifier(rawValue)
    }

    /// Nil for the gutter, which is not one of the columns the user chooses.
    init?(_ column: NSTableColumn) {
        self.init(rawValue: column.identifier.rawValue)
    }
}

/// The columns: what the user chose, on the table, and back.
extension TrafficTableController: NSMenuDelegate {
    private static let gutterWidth: CGFloat = 20
    private static let narrowestPath: CGFloat = 160

    func addColumns() {
        let gutter = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("gutter"))
        gutter.title = ""
        gutter.width = Self.gutterWidth
        gutter.minWidth = Self.gutterWidth
        gutter.maxWidth = Self.gutterWidth
        table.addTableColumn(gutter)
        for column in TrafficColumn.allCases {
            let added = NSTableColumn(identifier: column.identifier)
            added.title = column.title
            added.minWidth = column == .path ? Self.narrowestPath : 40
            added.sortDescriptorPrototype = NSSortDescriptor(key: column.rawValue, ascending: true)
            table.addTableColumn(added)
        }
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.delegate = self
        table.headerView?.menu = menu
    }

    func show(_ new: ColumnLayout) {
        guard new != layout else { return }
        layout = new
        apply(new)
    }

    func apply(_ layout: ColumnLayout) {
        applying = true
        defer { applying = false }
        // The gutter stays first.
        for (place, column) in layout.columns.enumerated() {
            let current = table.column(withIdentifier: column.id.identifier)
            if current != place + 1 {
                table.moveColumn(current, toColumn: place + 1)
            }
            let shown = table.tableColumns[place + 1]
            shown.isHidden = !column.shown
            if column.width > 0 {
                shown.width = column.width
            }
        }
        table.sortDescriptors = layout.sort.map {
            [NSSortDescriptor(key: $0.column.rawValue, ascending: $0.ascending)]
        } ?? []
        fill()
    }

    /// Gives the path what the other columns leave, until the user gives it a width.
    func fill() {
        guard layout[.path].width == 0,
              let path = table.tableColumn(withIdentifier: TrafficColumn.path.identifier)
        else { return }
        let shown = table.tableColumns.filter { !$0.isHidden }
        let others = shown.filter { $0 !== path }.reduce(0) { $0 + $1.width }
        let free = scrollView.contentView.bounds.width - others
            - table.intercellSpacing.width * CGFloat(shown.count)
        let wasApplying = applying
        applying = true
        path.width = max(Self.narrowestPath, free)
        applying = wasApplying
    }

    /// A choice made on the table itself.
    private func choose(_ chosen: ColumnLayout) {
        layout = chosen
        apply(chosen)
        onLayout(chosen)
    }

    func tableView(_: NSTableView, sortDescriptorsDidChange _: [NSSortDescriptor]) {
        guard !applying, let key = table.sortDescriptors.first?.key, let column = TrafficColumn(rawValue: key)
        else { return }
        var chosen = layout
        chosen.sort = TrafficSort.after(layout.sort, clicked: column)
        choose(chosen)
    }

    func tableView(_: NSTableView, shouldReorderColumn column: Int, toColumn destination: Int) -> Bool {
        column > 0 && destination != 0
    }

    func tableViewColumnDidMove(_: Notification) {
        guard !applying else { return }
        var chosen = layout
        chosen.order(table.tableColumns.compactMap { TrafficColumn($0) })
        layout = chosen
        onLayout(chosen)
    }

    func tableViewColumnDidResize(_ notification: Notification) {
        guard !applying,
              let resized = notification.userInfo?["NSTableColumn"] as? NSTableColumn,
              let column = TrafficColumn(resized)
        else { return }
        var chosen = layout
        chosen[column].width = resized.width
        layout = chosen
        fill()
        onLayout(chosen)
    }

    /// The menu of a row, and that of the header: what to show.
    func menuNeedsUpdate(_ menu: NSMenu) {
        if menu === table.menu {
            // Opened by VoiceOver, no row was clicked: it is of the selected one.
            fill(menu, row: table.clickedRow >= 0 ? table.clickedRow : table.selectedRow)
            return
        }
        menu.removeAllItems()
        for column in layout.columns {
            let item = NSMenuItem(title: column.id.title, action: #selector(toggleColumn), keyEquivalent: "")
            item.target = self
            item.representedObject = column.id.rawValue
            item.state = column.shown ? .on : .off
            item.isEnabled = column.id.canHide
            menu.addItem(item)
        }
        menu.addItem(.separator())
        let restore = NSMenuItem(
            title: String(localized: "Restore default"),
            action: #selector(restoreColumns),
            keyEquivalent: ""
        )
        restore.target = self
        menu.addItem(restore)
    }

    @objc private func toggleColumn(_ item: NSMenuItem) {
        guard let name = item.representedObject as? String, let column = TrafficColumn(rawValue: name)
        else { return }
        var chosen = layout
        chosen.toggle(column)
        choose(chosen)
    }

    @objc private func restoreColumns() {
        choose(.standard)
    }
}
