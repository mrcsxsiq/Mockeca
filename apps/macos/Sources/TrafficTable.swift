import AppKit
import SwiftUI

/// The requests, in the order and the columns the user chose. It is the table of AppKit: the one of
/// SwiftUI takes too long to take in a new row when there are ten thousand.
struct TrafficTable: NSViewRepresentable {
    /// As they are to be shown.
    let rows: [TrafficRow]
    let breakpoints: Set<Breakpoint>
    let layout: ColumnLayout
    let onLayout: (ColumnLayout) -> Void
    let onToggle: (Breakpoint) -> Void
    /// The button of a row that is a host and not a request.
    let onHost: (TrafficRow) -> Void
    var selected: TrafficRow.ID?
    var onSelect: (TrafficRow.ID?) -> Void = { _ in }
    var menu: (TrafficRow) -> RequestMenu = { RequestMenu(row: $0) }

    func makeCoordinator() -> TrafficTableController {
        TrafficTableController()
    }

    func makeNSView(context: Context) -> NSScrollView {
        context.coordinator.scrollView
    }

    func updateNSView(_: NSScrollView, context: Context) {
        let controller = context.coordinator
        controller.onLayout = onLayout
        controller.onToggle = onToggle
        controller.onHost = onHost
        controller.onSelect = onSelect
        controller.menu = menu
        controller.show(layout)
        controller.show(rows, breakpoints: breakpoints)
        controller.select(selected)
    }
}

/// Keeps the AppKit table in step with what is to be shown, and says what the user chose on it.
@MainActor
final class TrafficTableController: NSObject {
    /// Past this many rows coming and going at once, reading everything again is quicker.
    private static let largeChange = 1000

    /// How long the rows stay while the user scrolls: a new row takes a frame or two to draw.
    var scrollingHold = Duration.seconds(2)
    private var scrolling = false
    private var held: (rows: [TrafficRow], breakpoints: Set<Breakpoint>)?
    private var takenIn = ContinuousClock.now
    let scrollView = NSScrollView()
    let table: NSTableView = RequestsTableView()
    private(set) var rows: [TrafficRow] = []
    private(set) var breakpoints: Set<Breakpoint> = []
    var layout = ColumnLayout.standard
    /// True while the controller changes the columns itself, which is not a choice of the user.
    var applying = false
    var onLayout: (ColumnLayout) -> Void = { _ in }
    var onToggle: (Breakpoint) -> Void = { _ in }
    var onHost: (TrafficRow) -> Void = { _ in }
    var onSelect: (TrafficRow.ID?) -> Void = { _ in }
    var menu: (TrafficRow) -> RequestMenu = { RequestMenu(row: $0) }
    /// The row whose details are open, kept selected as rows come and go.
    private(set) var selected: TrafficRow.ID?
    /// True while the controller changes the rows or the selection itself.
    private var selecting = false

    override init() {
        super.init()
        table.style = .fullWidth
        table.rowSizeStyle = .custom
        table.rowHeight = 24
        table.intercellSpacing = NSSize(width: 12, height: 0)
        table.columnAutoresizingStyle = .noColumnAutoresizing
        table.allowsColumnReordering = true
        table.setAccessibilityLabel(String(localized: "Requests"))
        addColumns()
        table.dataSource = self
        table.delegate = self
        addRowMenu()

        scrollView.documentView = table
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.contentView.postsFrameChangedNotifications = true
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(widthChanged),
            name: NSView.frameDidChangeNotification,
            object: scrollView.contentView
        )
        for (name, action) in [
            (NSScrollView.willStartLiveScrollNotification, #selector(scrollingBegan)),
            (NSScrollView.didEndLiveScrollNotification, #selector(scrollingEnded)),
        ] {
            NotificationCenter.default.addObserver(self, selector: action, name: name, object: scrollView)
        }
        apply(layout)
    }

    func show(_ new: [TrafficRow], breakpoints marks: Set<Breakpoint>) {
        if scrolling, takenIn.duration(to: .now) < scrollingHold {
            held = (new, marks)
            return
        }
        takeIn(new, breakpoints: marks)
    }

    private func takeIn(_ new: [TrafficRow], breakpoints marks: Set<Breakpoint>) {
        held = nil
        takenIn = .now
        let marksChanged = marks != breakpoints
        breakpoints = marks
        let old = rows
        let anchor = firstOnScreen()
        let change = TableChange.between(old, new)
        selecting = true
        rows = new
        if let change, change.removed.count + change.inserted.count < Self.largeChange {
            table.beginUpdates()
            table.removeRows(at: change.removed, withAnimation: [])
            table.insertRows(at: change.inserted, withAnimation: [])
            table.endUpdates()
            if !change.updated.isEmpty {
                table.reloadData(forRowIndexes: change.updated, columnIndexes: IndexSet(0 ..< table.numberOfColumns))
            }
        } else {
            table.reloadData()
        }
        selecting = false
        select(selected)
        if marksChanged {
            table.reloadData(forRowIndexes: IndexSet(0 ..< rows.count), columnIndexes: [0])
        }
        scroll(backTo: anchor)
    }

    /// Selects the row with this id, when it is among those shown.
    func select(_ id: TrafficRow.ID?) {
        selected = id
        let place = id.flatMap { id in rows.firstIndex { $0.id == id } }
        let wanted = place.map { IndexSet(integer: $0) } ?? []
        guard table.selectedRowIndexes != wanted else { return }
        selecting = true
        table.selectRowIndexes(wanted, byExtendingSelection: false)
        selecting = false
    }

    /// The user chose a row, with the mouse or the keyboard, or none.
    func selectionChanged() {
        guard !selecting else { return }
        let index = table.selectedRow
        selected = rows.indices.contains(index) ? rows[index].id : nil
        onSelect(selected)
    }

    /// The first row on screen and how far from the top it is. At the top there is none: the table
    /// stays there and shows what arrives.
    private func firstOnScreen() -> (id: Int, offset: CGFloat)? {
        let first = table.rows(in: table.visibleRect).location
        guard first > 0, rows.indices.contains(first) else { return nil }
        return (rows[first].id, table.rect(ofRow: first).minY - scrollView.contentView.bounds.minY)
    }

    /// Keeps what the user is looking at where it is, as rows come in above it.
    private func scroll(backTo anchor: (id: Int, offset: CGFloat)?) {
        guard let anchor, let place = rows.firstIndex(where: { $0.id == anchor.id }) else { return }
        let clip = scrollView.contentView
        clip.scroll(to: NSPoint(x: clip.bounds.minX, y: table.rect(ofRow: place).minY - anchor.offset))
        scrollView.reflectScrolledClipView(clip)
    }

    @objc private func widthChanged() {
        fill()
    }

    @objc private func scrollingBegan() {
        scrolling = true
    }

    @objc private func scrollingEnded() {
        scrolling = false
        if let held {
            takeIn(held.rows, breakpoints: held.breakpoints)
        }
    }
}

/// A click on the row that is already selected clears the selection, which closes its details.
final class RequestsTableView: NSTableView {
    /// The delete key was typed on the selected row.
    var onDelete: (Int) -> Void = { _ in }

    override func keyDown(with event: NSEvent) {
        let deletes = event.specialKey == .delete || event.specialKey == .deleteForward
        let alone = event.modifierFlags.isDisjoint(with: [.command, .option, .control])
        if deletes, alone, selectedRow >= 0 {
            onDelete(selectedRow)
        } else {
            super.keyDown(with: event)
        }
    }

    override func mouseDown(with event: NSEvent) {
        let clicked = row(at: convert(event.locationInWindow, from: nil))
        click(clicked) { super.mouseDown(with: event) }
    }

    /// `track` follows the mouse until it is released, and selects as AppKit does.
    func click(_ clicked: Int, track: () -> Void) {
        let again = clicked >= 0 && clicked == selectedRow
        track()
        if again, clicked == selectedRow {
            deselectAll(nil)
        }
    }
}
