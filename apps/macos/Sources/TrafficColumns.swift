import Foundation

/// The columns of the traffic table, in their default order.
enum TrafficColumn: String, CaseIterable, Codable {
    case time, device, method, path, status, duration, size, answeredBy, host, type

    private static let titles: [TrafficColumn: String] = [
        .time: String(localized: "Time"),
        .device: String(localized: "Device"),
        .method: String(localized: "Method"),
        .path: String(localized: "Path"),
        .status: String(localized: "Status"),
        .duration: String(localized: "Duration"),
        .size: String(localized: "Size"),
        .answeredBy: String(localized: "Answered by"),
        .host: String(localized: "Host"),
        .type: String(localized: "Type"),
    ]

    /// A path of width 0 takes what the others leave.
    private static let widths: [TrafficColumn: Double] = [
        .time: 70, .device: 112, .method: 62, .path: 0, .status: 54,
        .duration: 66, .size: 72, .answeredBy: 160, .host: 172, .type: 84,
    ]

    var title: String {
        Self.titles[self] ?? rawValue
    }

    var defaultWidth: Double {
        Self.widths[self] ?? 80
    }

    var shownByDefault: Bool {
        ![.device, .size, .host, .type].contains(self)
    }

    /// The table is of requests: their path always shows.
    var canHide: Bool {
        self != .path
    }
}

struct TrafficSort: Codable, Equatable {
    var column: TrafficColumn
    var ascending: Bool

    /// A click on a header goes from ascending to descending, and then back to no sort.
    static func after(_ old: TrafficSort?, clicked column: TrafficColumn) -> TrafficSort? {
        guard let old, old.column == column else { return TrafficSort(column: column, ascending: true) }
        return old.ascending ? TrafficSort(column: column, ascending: false) : nil
    }
}

/// Which columns show, in what order, how wide and sorted by which: what the user chose.
struct ColumnLayout: Codable, Equatable {
    struct Column: Codable, Equatable, Identifiable {
        let id: TrafficColumn
        var shown: Bool
        var width: Double
    }

    var columns: [Column]
    /// None is the newest first.
    var sort: TrafficSort?

    static let standard = ColumnLayout(columns: TrafficColumn.allCases.map(Column.standard))

    subscript(id: TrafficColumn) -> Column {
        get { columns.first { $0.id == id } ?? .standard(id) }
        set {
            guard let index = columns.firstIndex(where: { $0.id == id }) else { return }
            columns[index] = newValue
        }
    }

    mutating func toggle(_ id: TrafficColumn) {
        guard id.canHide else { return }
        self[id].shown.toggle()
        if !self[id].shown, sort?.column == id {
            sort = nil
        }
    }

    /// Moves the columns at `source` before the one now at `destination`, as a list reorders.
    mutating func move(from source: IndexSet, to destination: Int) {
        let moved = source.map { columns[$0] }
        let before = source.count { $0 < destination }
        for index in source.reversed() {
            columns.remove(at: index)
        }
        columns.insert(contentsOf: moved, at: destination - before)
    }

    /// Moves one column `offset` places down the list, or up when negative.
    mutating func move(_ id: TrafficColumn, by offset: Int) {
        guard let index = columns.firstIndex(where: { $0.id == id }) else { return }
        let target = index + offset
        guard columns.indices.contains(target) else { return }
        columns.swapAt(index, target)
    }

    /// Puts the columns in the order of `ids`.
    mutating func order(_ ids: [TrafficColumn]) {
        columns = ids.map { self[$0] }
    }

    /// What was kept, with any column added since at the end.
    static func restored(from data: Data?) -> ColumnLayout {
        guard let data, var kept = try? JSONDecoder().decode(ColumnLayout.self, from: data) else {
            return .standard
        }
        let known = Set(kept.columns.map(\.id))
        kept.columns += TrafficColumn.allCases.filter { !known.contains($0) }.map(Column.standard)
        return kept
    }
}

extension ColumnLayout.Column {
    static func standard(_ id: TrafficColumn) -> ColumnLayout.Column {
        ColumnLayout.Column(id: id, shown: id.shownByDefault, width: id.defaultWidth)
    }
}
