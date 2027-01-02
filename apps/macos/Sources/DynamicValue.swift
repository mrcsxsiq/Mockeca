import Foundation

/// A value that the engine fills in on every call (SPEC section 4).
struct DynamicValue: Identifiable {
    /// What goes between the braces.
    let name: String
    let title: String

    var id: String {
        name
    }

    var placeholder: String {
        "{{\(name)}}"
    }

    static let all = [
        DynamicValue(name: "now", title: String(localized: "Current date and time")),
        DynamicValue(name: "today", title: String(localized: "Today’s date")),
        DynamicValue(name: "uuid", title: String(localized: "Random ID")),
        DynamicValue(name: "number 1 100", title: String(localized: "Number from 1 to 100")),
        DynamicValue(name: "name", title: String(localized: "Person name")),
        DynamicValue(name: "path.id", title: String(localized: "Path parameter")),
        DynamicValue(name: "query.page", title: String(localized: "URL parameter")),
        DynamicValue(name: "body.order", title: String(localized: "Request field")),
        DynamicValue(name: "count", title: String(localized: "Number of this call")),
    ]
}
