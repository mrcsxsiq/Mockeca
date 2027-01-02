import AppKit

/// The cells of the rows.
extension TrafficTableController: NSTableViewDataSource, NSTableViewDelegate {
    func numberOfRows(in _: NSTableView) -> Int {
        rows.count
    }

    /// A host that is not read is not a request: it has nothing to open. One that was refused
    /// has why to show.
    func tableView(_: NSTableView, shouldSelectRow index: Int) -> Bool {
        guard rows.indices.contains(index) else { return false }
        if case .refused = rows[index].outcome {
            return true
        }
        return !rows[index].method.isEmpty
    }

    func tableViewSelectionDidChange(_: Notification) {
        selectionChanged()
    }

    func tableView(_: NSTableView, viewFor column: NSTableColumn?, row index: Int) -> NSView? {
        guard let column, rows.indices.contains(index) else { return nil }
        let row = rows[index]
        switch TrafficColumn(column) {
        case nil:
            return gutterCell(row)
        case .path:
            let cell = reuse(PathCell(frame: .zero))
            cell.show(row) { [weak self] in self?.onHost(row) }
            return cell
        case .answeredBy:
            return authorCell(row)
        case let column?:
            return textCell(column, row)
        }
    }

    private func reuse<Cell: NSView>(_ make: @autoclosure () -> Cell) -> Cell {
        let identifier = NSUserInterfaceItemIdentifier(String(describing: Cell.self))
        if let cell = table.makeView(withIdentifier: identifier, owner: nil) as? Cell {
            return cell
        }
        let cell = make()
        cell.identifier = identifier
        return cell
    }

    private func gutterCell(_ row: TrafficRow) -> NSView? {
        guard let breakpoint = row.breakpoint else { return nil }
        let cell = reuse(BreakpointCell(frame: .zero))
        cell.show(path: row.path, sides: breakpoints.sides(of: breakpoint)) { [weak self] in
            self?.onToggle(breakpoint)
        }
        return cell
    }

    private func authorCell(_ row: TrafficRow) -> NSView {
        guard let author = row.author else {
            let cell = reuse(TextCell(frame: .zero))
            cell.show(row.answeredByText, color: .secondaryLabelColor)
            return cell
        }
        let cell = reuse(TagCell(frame: .zero))
        let explanation = switch author {
        case .popup: String(localized: "The JSON you typed")
        case let .mock(name): String(localized: "The mock \(name)")
        case let .rule(name): String(localized: "The rule \(name)")
        case let .scenario(name): String(localized: "The scenario \(name)")
        case .noMock: String(localized: "The project has no mock for it")
        case let .network(profile): String(localized: "Lost on the \(profile.title) network of the device")
        }
        cell.show(row.answeredByText, help: explanation)
        return cell
    }

    private func textCell(_ column: TrafficColumn, _ row: TrafficRow) -> NSView {
        let cell = reuse(TextCell(frame: .zero))
        let digits = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .regular)
        switch column {
        case .method:
            cell.show(row.method, font: .monospacedSystemFont(ofSize: 12, weight: .regular))
        case .status:
            showStatus(row, in: cell)
        case .time:
            cell.show(row.timeText, color: .secondaryLabelColor, font: digits)
        case .duration:
            cell.show(row.durationText, color: .secondaryLabelColor, font: digits)
        case .size:
            cell.show(row.sizeText, color: .secondaryLabelColor, font: digits)
        case .device:
            cell.show(row.deviceText ?? "", color: .secondaryLabelColor)
        case .host:
            cell.show(row.host, color: .secondaryLabelColor, help: row.host)
        default:
            cell.show(row.typeText, color: .secondaryLabelColor, help: row.contentType)
        }
        return cell
    }

    private func showStatus(_ row: TrafficRow, in cell: TextCell) {
        let text = row.statusText
        let failure = NSColor(resource: .failure)
        let strong = NSFont.systemFont(ofSize: 13, weight: .semibold)
        switch row.outcome {
        case .held:
            cell.show(text, color: .controlAccentColor, font: strong)
        case .gaveUp:
            cell.show(text, color: failure, help: String(localized: "The app closed the connection without an answer"))
        case .dropped:
            let help = String(localized: "The connection was closed with no answer, on purpose")
            cell.show(text, color: failure, help: help)
        case .stalled:
            cell.show(text, color: .secondaryLabelColor, help: String(localized: "Never answered, on purpose"))
        case let .failed(reason):
            cell.show(text, color: failure, help: reason)
        default:
            let status = row.status ?? 0
            cell.show(
                text,
                color: status >= 400 ? failure : status == 0 ? .secondaryLabelColor : .labelColor,
                font: status == 0 ? .systemFont(ofSize: 13) : strong
            )
        }
    }
}
