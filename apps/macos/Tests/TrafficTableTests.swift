import AppKit
@testable import Mockeca
import Testing

@MainActor
struct TableChangeTests {
    private func rows(_ ids: [Int], status: [Int: Int] = [:]) -> [TrafficRow] {
        ids.map { id in
            let outcome: TrafficRow.Outcome = status[id].map { .answered($0) } ?? .waiting
            return TrafficRow(id: id, time: .distantPast, method: "GET", host: "h", path: "/", outcome: outcome)
        }
    }

    @Test func newRowsOnTopOldOnesGoneAndThoseThatChanged() {
        let change = TableChange.between(rows([3, 2, 1]), rows([5, 4, 3, 2], status: [2: 200]))

        #expect(change == TableChange(removed: [2], inserted: [0, 1], updated: [3]))
    }

    @Test func rowsSortedByAColumnAreComparedInAnyOrder() {
        let change = TableChange.between(rows([1, 3, 2]), rows([1, 4, 2], status: [2: 200]))

        #expect(change == TableChange(removed: [1], inserted: [1], updated: [2]))
    }

    @Test func emptyingAndFillingTheTable() {
        #expect(TableChange.between(rows([2, 1]), []) == TableChange(removed: [0, 1]))
        #expect(TableChange.between([], rows([2, 1])) == TableChange(inserted: [0, 1]))
    }

    @Test func rowsThatChangePlacesAreReadAgain() {
        #expect(TableChange.between(rows([3, 2, 1]), rows([1, 2, 3])) == nil)
    }
}

@MainActor
struct TrafficTableTests {
    private func traffic(_ count: Int) -> TrafficModel {
        let traffic = TrafficModel()
        traffic.apply((1 ... count).map { id in
            .request(
                id: UInt64(id),
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/v1/orders/\(id)",
                via: 9090,
                from: nil,
                at: .now
            )
        })
        return traffic
    }

    private func controller(showing rows: [TrafficRow]) -> TrafficTableController {
        let controller = TrafficTableController()
        controller.scrollView.frame = NSRect(x: 0, y: 0, width: 900, height: 300)
        controller.scrollView.layoutSubtreeIfNeeded()
        controller.show(rows, breakpoints: [])
        return controller
    }

    private func text(_ controller: TrafficTableController, _ column: TrafficColumn, row: Int) -> String? {
        let place = controller.table.column(withIdentifier: column.identifier)
        let cell = controller.table.view(atColumn: place, row: row, makeIfNecessary: true)
        return (cell as? NSTableCellView)?.textField?.stringValue
    }

    private func visible(_ controller: TrafficTableController) -> [TrafficColumn] {
        controller.table.tableColumns.filter { !$0.isHidden }.compactMap { TrafficColumn($0) }
    }

    @Test func theRowsAreOnTheTableWithTheirColumns() {
        let model = traffic(3)
        model.apply([
            .response(id: 1, status: 200),
            .answered(id: 2, status: 418, by: .mock(name: "Teapot")),
            .passedThrough(host: "example.com", listed: false),
        ])

        let controller = controller(showing: model.rows.shown(matching: "", device: nil, sort: nil))

        #expect(controller.table.numberOfRows == 4)
        #expect(visible(controller) == [.time, .method, .path, .status, .duration, .answeredBy])
        #expect(text(controller, .path, row: 0) == "example.com")
        #expect(text(controller, .path, row: 1) == "/v1/orders/3")
        #expect(text(controller, .status, row: 2) == "418")
        #expect(text(controller, .answeredBy, row: 2) == "Teapot")
        #expect(text(controller, .answeredBy, row: 3) == "Server")
        #expect(text(controller, .method, row: 3) == "GET")
    }

    @Test func rowsComeAndChangeWithoutReadingTheTableAgain() {
        let model = traffic(2)
        let controller = controller(showing: model.rows.reversed())

        model.apply([
            .response(id: 1, status: 204),
            .request(
                id: 3,
                method: "PUT",
                scheme: "https",
                host: "h",
                port: nil,
                target: "/new",
                via: 9090,
                from: nil,
                at: .now
            ),
        ])
        controller.show(model.rows.reversed(), breakpoints: [])

        #expect(controller.table.numberOfRows == 3)
        #expect(text(controller, .path, row: 0) == "/new")
        #expect(text(controller, .status, row: 2) == "204")
    }

    @Test func theOpenRowStaysSelectedAsRowsComeAndGo() {
        let traffic = traffic(3)
        let controller = controller(showing: traffic.rows.reversed())
        var reported: [TrafficRow.ID?] = []
        controller.onSelect = { reported.append($0) }

        // The user chooses a row.
        controller.table.selectRowIndexes([1], byExtendingSelection: false)
        #expect(reported == [traffic.rows[1].id])

        // Rows that come in, and a filter that hides it, are not choices of the user.
        let chosen = traffic.rows[1].id
        controller.show(Array(traffic.rows.reversed().dropFirst()), breakpoints: [])
        #expect(controller.table.selectedRow == 0)
        controller.show([traffic.rows[0]], breakpoints: [])
        #expect(controller.table.selectedRow == -1)
        #expect(controller.selected == chosen)
        controller.show(traffic.rows.reversed(), breakpoints: [])
        #expect(controller.table.selectedRow == 1)

        controller.select(nil)
        #expect(controller.table.selectedRow == -1)
        #expect(reported.count == 1)
    }

    @Test func aPathAndAHostThatFitAreNotCut() throws {
        let controller = controller(showing: traffic(1).rows)
        let place = controller.table.column(withIdentifier: TrafficColumn.path.identifier)
        let cell = try #require(controller.table.view(atColumn: place, row: 0, makeIfNecessary: true) as? PathCell)
        cell.layoutSubtreeIfNeeded()
        let fields = cell.subviews.compactMap { $0 as? NSTextField }

        #expect(fields.count == 2)
        for field in fields {
            let needed = try #require(field.cell?.cellSize.width)
            #expect(field.frame.width >= needed, "\(field.stringValue) is cut")
        }
    }

    @Test func rowsWaitWhileTheTableIsScrolled() {
        let model = traffic(2)
        let controller = controller(showing: model.rows.reversed())
        let post = { (name: Notification.Name) in
            NotificationCenter.default.post(name: name, object: controller.scrollView)
        }
        controller.scrollingHold = .seconds(60)

        post(NSScrollView.willStartLiveScrollNotification)
        controller.show(Array(traffic(3).rows.reversed()), breakpoints: [])
        #expect(controller.table.numberOfRows == 2)

        post(NSScrollView.didEndLiveScrollNotification)
        #expect(controller.table.numberOfRows == 3)
    }

    @Test func aLongScrollStillTakesRowsIn() {
        let controller = controller(showing: traffic(2).rows.reversed())
        controller.scrollingHold = .zero

        NotificationCenter.default.post(
            name: NSScrollView.willStartLiveScrollNotification,
            object: controller.scrollView
        )
        controller.show(Array(traffic(3).rows.reversed()), breakpoints: [])

        #expect(controller.table.numberOfRows == 3)
    }

    @Test func whatTheUserChoseIsOnTheTable() {
        let controller = controller(showing: traffic(1).rows)
        var layout = ColumnLayout.standard
        layout.move(.method, by: -2)
        layout.toggle(.time)
        layout.toggle(.device)
        layout[.status].width = 90
        layout.sort = TrafficSort(column: .status, ascending: false)

        controller.show(layout)

        #expect(visible(controller) == [.method, .device, .path, .status, .duration, .answeredBy])
        #expect(controller.table.tableColumns.first?.identifier.rawValue == "gutter")
        #expect(controller.table.tableColumn(withIdentifier: TrafficColumn.status.identifier)?.width == 90)
        #expect(controller.table.sortDescriptors.map(\.key) == ["status"])
        #expect(text(controller, .device, row: 0) == "This Mac")
    }

    @Test func aClickOnAHeaderAndTheMenuOfTheHeaderSayWhatWasChosen() throws {
        let controller = controller(showing: traffic(1).rows)
        var chosen: [ColumnLayout] = []
        controller.onLayout = { chosen.append($0) }

        let prototype = NSSortDescriptor(key: "status", ascending: true)
        controller.table.sortDescriptors = [prototype]
        #expect(chosen.last?.sort == TrafficSort(column: .status, ascending: true))

        let menu = try #require(controller.table.headerView?.menu)
        controller.menuNeedsUpdate(menu)
        let device = try #require(menu.items.first { $0.title == TrafficColumn.device.title })
        #expect(device.state == .off)
        menu.performActionForItem(at: menu.index(of: device))
        #expect(chosen.last?[.device].shown == true)

        menu.performActionForItem(at: menu.items.count - 1)
        #expect(chosen.last == .standard)
    }

    @Test func aResizedColumnKeepsItsWidth() throws {
        let controller = controller(showing: traffic(1).rows)
        var chosen: [ColumnLayout] = []
        controller.onLayout = { chosen.append($0) }
        let path = try #require(controller.table.tableColumn(withIdentifier: TrafficColumn.path.identifier))
        // It takes what the others leave.
        #expect(path.width > 300)

        path.width = 200

        #expect(chosen.last?[.path].width == 200)
        controller.table.moveColumn(1, toColumn: 2)
        #expect(chosen.last?.columns.prefix(3).map(\.id) == [.device, .time, .method])
    }

    @Test func theGutterHoldsRequestsLikeTheRow() throws {
        let model = traffic(1)
        let controller = controller(showing: model.rows)
        var toggled: [Breakpoint] = []
        controller.onToggle = { toggled.append($0) }

        let cell = controller.table.view(atColumn: 0, row: 0, makeIfNecessary: true) as? BreakpointCell
        let button = try #require(cell?.button)
        #expect(button.accessibilityLabel() == "Stop at /v1/orders/1")
        button.performClick(nil)

        #expect(toggled == [Breakpoint(method: "GET", host: "api.example.com", path: "/v1/orders/1")])
    }

    /// The done-when of the table: it takes in new rows quickly with ten thousand of them.
    @Test func tenThousandRowsTakeInANewOne() {
        let model = traffic(TrafficModel.limit)
        let controller = controller(showing: model.rows.reversed())

        let took = ContinuousClock().measure {
            model.apply([.response(id: 1, status: 200)])
            controller.show(model.rows.shown(matching: "", device: nil, sort: nil), breakpoints: [])
        }

        #expect(controller.table.numberOfRows == TrafficModel.limit)
        // Far above what it takes here (a few milliseconds), for a busy machine of the CI.
        #expect(took < .seconds(1))
    }
}
