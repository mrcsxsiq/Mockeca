import AppKit
@testable import Mockeca
import Testing

/// What is seen of a stopped request while Mockeca is behind.
@MainActor
struct MenuBarTests {
    private final class Said {
        var inFront = false
        var posted: [UInt64] = []
        var withdrawn: [UInt64] = []
    }

    private func held(_ id: UInt64, gaveUp: Bool = false) -> HeldRequest {
        var held = HeldRequest(id: id, method: "GET", host: "api.example.com", path: "/v1/\(id)", since: .now)
        held.gaveUp = gaveUp
        return held
    }

    private func alerts(_ said: Said) -> HeldAlerts {
        HeldAlerts(
            inFront: { said.inFront },
            post: { said.posted.append($0.id) },
            withdraw: { said.withdrawn += $0 }
        )
    }

    @Test func aRequestStoppedBehindIsSaidOnce() {
        let said = Said()
        let alerts = alerts(said)
        alerts.update([held(1)])
        alerts.update([held(1), held(2)])
        #expect(said.posted == [1, 2])

        alerts.update([held(2, gaveUp: true)])
        #expect(said.withdrawn == [1, 2])
        #expect(said.posted == [1, 2])
    }

    @Test func oneStoppedInFrontIsNotSaidLater() {
        let said = Said()
        let alerts = alerts(said)
        said.inFront = true
        alerts.update([held(1)])
        said.inFront = false
        alerts.update([held(1)])
        #expect(said.posted.isEmpty)
    }

    @Test func theMenuSaysWhatIsStopped() {
        let quiet = MenuBarItem.menu(for: MenuBarState(listening: true), target: nil)
        #expect(quiet.items.map(\.title) == ["Show Mockeca", "Pause Capture", "", "Quit Mockeca"])
        #expect(quiet.items[1].isEnabled)

        let stopped = MenuBarState(listening: false, paused: true, stopped: 2)
        let menu = MenuBarItem.menu(for: stopped, target: nil)
        #expect(menu.items.first?.title == "2 requests stopped")
        #expect(menu.items.first?.isEnabled == false)
        #expect(menu.items[3].title == "Resume Capture")
        #expect(!menu.items[3].isEnabled)
    }

    @Test func theIconSaysWhetherItCapturesAndWaits() {
        #expect(MenuBarState().label == "Mockeca, capturing")
        #expect(MenuBarState(paused: true).label == "Mockeca, paused")
        #expect(MenuBarState(stopped: 1).label == "Mockeca, 1 request stopped")
        #expect(MenuBarState().image == .menuBarCapturing)
        #expect(MenuBarState(paused: true).image == .menuBarPaused)
    }
}
