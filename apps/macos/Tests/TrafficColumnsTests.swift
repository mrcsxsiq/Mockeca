import Foundation
@testable import Mockeca
import Testing

struct TrafficColumnsTests {
    private func shown(_ layout: ColumnLayout) -> [TrafficColumn] {
        layout.columns.filter(\.shown).map(\.id)
    }

    @Test func theTableStartsWithTheColumnsOfTheSpec() {
        #expect(shown(.standard) == [.time, .method, .path, .status, .duration, .answeredBy])
        #expect(ColumnLayout.standard.columns.map(\.id) == TrafficColumn.allCases)
        #expect(ColumnLayout.standard.sort == nil)
        #expect(TrafficColumn.allCases.allSatisfy { !$0.title.isEmpty })
    }

    @Test func thePathCannotBeHidden() {
        var layout = ColumnLayout.standard

        layout.toggle(.path)
        layout.toggle(.device)

        #expect(shown(layout) == [.time, .device, .method, .path, .status, .duration, .answeredBy])
    }

    @Test func hidingTheSortedColumnEndsTheSort() {
        var layout = ColumnLayout.standard
        layout.sort = TrafficSort(column: .status, ascending: true)

        layout.toggle(.time)
        #expect(layout.sort != nil)
        layout.toggle(.status)
        #expect(layout.sort == nil)
    }

    @Test func columnsMoveByDraggingAndByButtons() {
        var layout = ColumnLayout.standard

        layout.move(from: [3], to: 0)
        #expect(layout.columns.prefix(4).map(\.id) == [.path, .time, .device, .method])
        layout.move(from: [0], to: 2)
        #expect(layout.columns.prefix(3).map(\.id) == [.time, .path, .device])
        layout.move(.path, by: -1)
        layout.move(.path, by: -1)
        #expect(layout.columns.first?.id == .path)
    }

    @Test func aHeaderSortsUpThenDownThenNotAtAll() {
        let ascending = TrafficSort.after(nil, clicked: .status)
        let descending = TrafficSort.after(ascending, clicked: .status)

        #expect(ascending == TrafficSort(column: .status, ascending: true))
        #expect(descending == TrafficSort(column: .status, ascending: false))
        #expect(TrafficSort.after(descending, clicked: .status) == nil)
        #expect(TrafficSort.after(descending, clicked: .size) == TrafficSort(column: .size, ascending: true))
    }

    @Test func whatWasKeptComesBackWithTheColumnsAddedSince() throws {
        var kept = ColumnLayout.standard
        kept.columns.removeAll { $0.id == .type }
        kept.move(.time, by: 1)

        let restored = try ColumnLayout.restored(from: JSONEncoder().encode(kept))

        #expect(restored.columns.map(\.id) == kept.columns.map(\.id) + [.type])
        #expect(ColumnLayout.restored(from: Data("not it".utf8)) == .standard)
        #expect(ColumnLayout.restored(from: nil) == .standard)
    }

    @MainActor @Test func theChoiceIsRemembered() throws {
        let name = "app.mockeca.tests.\(UUID())"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }

        let first = TrafficViewState(defaults: defaults)
        first.layout.toggle(.size)
        first.layout[.path].width = 420

        let second = TrafficViewState(defaults: defaults)
        #expect(second.layout == first.layout)
        #expect(second.layout[.size].shown)
    }
}
