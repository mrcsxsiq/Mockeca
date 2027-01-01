import Foundation
import Observation

/// How the user looks at the traffic: the columns, which are remembered, and the filters.
@MainActor @Observable
final class TrafficViewState {
    private static let key = "trafficColumns"

    private let defaults: UserDefaults

    var layout: ColumnLayout {
        didSet {
            guard layout != oldValue, let data = try? JSONEncoder().encode(layout) else { return }
            defaults.set(data, forKey: Self.key)
        }
    }

    /// Shows only the requests that have this in their method, address, status or answer.
    var text = ""
    /// Shows only the requests of the device with this name; none shows all.
    var device: String?
    /// The row whose details are open.
    var selected: TrafficRow.ID?
    /// The tab of the details.
    var tab = InspectorTab.response

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        layout = ColumnLayout.restored(from: defaults.data(forKey: Self.key))
    }

    /// Whether some rows may be left out.
    var filtering: Bool {
        device != nil || !text.trimmingCharacters(in: .whitespaces).isEmpty
    }

    func shown(of rows: [TrafficRow]) -> [TrafficRow] {
        rows.shown(matching: text, device: device, sort: layout.sort)
    }
}
