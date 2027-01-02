import AppKit
@testable import Mockeca
import Testing

@MainActor
struct RequestMenuTests {
    /// Three requests, of which the second has its whole answer, and a host that is not read.
    private func traffic() -> TrafficModel {
        let traffic = TrafficModel()
        traffic.apply((1 ... 3).map { id in
            .request(
                id: UInt64(id),
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/v1/orders/\(id)?page=1",
                via: 9090,
                from: nil,
                at: .now
            )
        })
        traffic.apply([
            .response(id: 2, status: 200),
            .done(id: 2, durationMs: 12, size: 2, contentType: nil),
            .passedThrough(host: "cdn.example.com", listed: false),
        ])
        return traffic
    }

    private func allowed(_ menu: RequestMenu) -> Set<RequestAction> {
        Set(RequestAction.allCases.filter(menu.allows))
    }

    @Test func whatCanBeDoneDependsOnTheRequest() {
        let rows = traffic().rows

        #expect(allowed(RequestMenu()).isEmpty)
        #expect(allowed(RequestMenu(row: rows[0]))
            == [.stopAtRequest, .stopAtResponse, .createRule, .repeatRequest, .copyCurl, .remove])
        #expect(allowed(RequestMenu(row: rows[1])) == [
            .save, .saveAndEdit, .mock, .stopAtRequest, .stopAtResponse, .createRule,
            .repeatRequest, .copyCurl, .remove,
        ])
        #expect(!RequestMenu(row: rows[1], paused: true).allows(.repeatRequest))
        // A host that is not read has no request.
        #expect(allowed(RequestMenu(row: rows[3])) == [.remove])
    }

    @Test func theKeysAreThoseOfTheSpec() {
        let keys = RequestAction.allCases.compactMap { action in
            action.key.map { (action, $0.character) }
        }

        #expect(keys.map(\.0) == [.save, .saveAndEdit, .mock, .stopAtRequest, .repeatRequest, .remove])
        #expect(String(keys.map(\.1).dropLast()) == "sembr")
    }

    @Test func stoppingFromTheMenuMarksAndUnmarksEachSide() throws {
        let capture = Capture()
        let view = TrafficViewState()
        capture.traffic.apply([
            .request(
                id: 1,
                method: "GET",
                scheme: "https",
                host: "api.example.com",
                port: nil,
                target: "/v1/orders",
                via: 9090,
                from: nil,
                at: .now
            ),
        ])
        let row = try #require(capture.traffic.rows.first)

        capture.requestMenu(for: row, view: view).run(.stopAtResponse)

        let menu = capture.requestMenu(for: row, view: view)
        #expect(menu.checks(.stopAtResponse))
        #expect(!menu.checks(.stopAtRequest))
        menu.run(.stopAtResponse)
        #expect(capture.traffic.breakpoints.isEmpty)
    }

    @Test func removingTheSelectedRowSelectsTheNextOneOnScreen() {
        let capture = Capture()
        let view = TrafficViewState()
        capture.traffic.apply((1 ... 3).map { id in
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
        // The newest is on top: the one below the second is the first.
        let shown = view.shown(of: capture.traffic.rows)
        view.selected = shown[1].id

        capture.requestMenu(for: shown[1], view: view).run(.remove)
        #expect(view.selected == shown[2].id)

        capture.requestMenu(for: shown[2], view: view).run(.remove)
        #expect(view.selected == shown[0].id)

        capture.requestMenu(for: shown[0], view: view).run(.remove)
        #expect(view.selected == nil)
        #expect(capture.traffic.rows.isEmpty)
    }

    @Test func rowsAreStillFoundAfterOneIsTakenOut() {
        let traffic = traffic()
        let ids = traffic.rows.map(\.id)

        traffic.remove(ids[1])
        traffic.remove(ids[3])

        #expect(traffic.rows.map(\.id) == [ids[0], ids[2]])
        #expect(traffic.requestCount == 2)
        #expect(traffic.row(ids[1]) == nil)
        traffic.apply([.response(id: 3, status: 204), .response(id: 2, status: 500)])
        #expect(traffic.row(ids[2])?.outcome == .answered(204))
        // The host shows again with its next connection.
        traffic.apply([.passedThrough(host: "cdn.example.com", listed: false)])
        #expect(traffic.rows.last?.host == "cdn.example.com")
    }

    private func controller(_ rows: [TrafficRow], chosen: @escaping @MainActor (RequestAction, TrafficRow) -> Void)
        -> TrafficTableController
    {
        let controller = TrafficTableController()
        controller.scrollView.frame = NSRect(x: 0, y: 0, width: 900, height: 300)
        controller.menu = { RequestMenu(row: $0, sides: StopSides(request: true), perform: chosen) }
        controller.show(rows, breakpoints: [])
        return controller
    }

    @Test func theMenuOfARowHasTheActionsAndTheirKeys() throws {
        let rows = traffic().rows
        var chosen: [RequestAction] = []
        let controller = controller([rows[1]]) { action, _ in chosen.append(action) }
        let menu = try #require(controller.table.menu)

        controller.fill(menu, row: 0)

        let items = menu.items.filter { !$0.isSeparatorItem }
        #expect(items.map(\.title) == RequestAction.allCases.map(\.title))
        #expect(menu.items.count == items.count + 2)
        #expect(items.map(\.keyEquivalent) == ["s", "e", "m", "b", "", "", "r", "", "\u{8}"])
        #expect(items.map(\.isEnabled) == [true, true, true, true, true, true, true, true, true])
        #expect(items[3].state == .on)
        controller.menuChosen(items[6])
        #expect(chosen == [.repeatRequest])
        controller.fill(menu, row: -1)
        #expect(menu.items.isEmpty)
    }

    @Test func theDeleteKeyRemovesTheSelectedRow() throws {
        let rows = traffic().rows
        var removed: [TrafficRow.ID] = []
        let controller = controller([rows[0]]) { action, row in
            if action == .remove {
                removed.append(row.id)
            }
        }
        let delete = try #require(NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: [],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            characters: "\u{7F}",
            charactersIgnoringModifiers: "\u{7F}",
            isARepeat: false,
            keyCode: 51
        ))

        controller.table.keyDown(with: delete)
        #expect(removed.isEmpty)
        controller.table.selectRowIndexes([0], byExtendingSelection: false)
        controller.table.keyDown(with: delete)

        #expect(removed == [rows[0].id])
    }
}
