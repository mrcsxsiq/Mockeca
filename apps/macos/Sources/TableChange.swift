import Foundation

/// What changes between the rows a table shows and those it has to show.
struct TableChange: Equatable {
    /// Places in the old rows.
    var removed = IndexSet()
    /// Places in the new rows.
    var inserted = IndexSet()
    var updated = IndexSet()

    /// Nil when rows that stay changed places among themselves, as when a sort changes: the table
    /// then reads everything again.
    static func between(_ old: [TrafficRow], _ new: [TrafficRow]) -> TableChange? {
        if newestFirst(old), newestFirst(new) {
            return inStep(old, new)
        }
        return inAnyOrder(old, new)
    }

    private static func newestFirst(_ rows: [TrafficRow]) -> Bool {
        var last = Int.max
        for row in rows {
            guard row.id < last else { return false }
            last = row.id
        }
        return true
    }

    /// The usual case, and the quick one: both lists newest first, walked together.
    private static func inStep(_ old: [TrafficRow], _ new: [TrafficRow]) -> TableChange {
        var change = TableChange()
        var before = 0
        var after = 0
        while before < old.count, after < new.count {
            if new[after].id > old[before].id {
                change.inserted.insert(after)
                after += 1
            } else if old[before].id > new[after].id {
                change.removed.insert(before)
                before += 1
            } else {
                if old[before] != new[after] {
                    change.updated.insert(after)
                }
                before += 1
                after += 1
            }
        }
        change.removed.insert(integersIn: before ..< old.count)
        change.inserted.insert(integersIn: after ..< new.count)
        return change
    }

    /// For a table sorted by one of its columns.
    private static func inAnyOrder(_ old: [TrafficRow], _ new: [TrafficRow]) -> TableChange? {
        let oldIDs = Set(old.map(\.id))
        let newIDs = Set(new.map(\.id))
        var change = TableChange()
        var kept: [TrafficRow] = []
        for (place, row) in old.enumerated() {
            if newIDs.contains(row.id) {
                kept.append(row)
            } else {
                change.removed.insert(place)
            }
        }
        var next = kept.startIndex
        for (place, row) in new.enumerated() {
            if !oldIDs.contains(row.id) {
                change.inserted.insert(place)
                continue
            }
            guard next < kept.endIndex, kept[next].id == row.id else { return nil }
            if kept[next] != row {
                change.updated.insert(place)
            }
            next += 1
        }
        return change
    }
}
