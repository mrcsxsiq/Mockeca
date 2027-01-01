import Foundation

/// A value that the engine fills in on every call (SPEC section 4).
struct DynamicValue: Identifiable {
    /// What goes between the braces.
    let token: String
    let title: String

    var id: String {
        token
    }

    var placeholder: String {
        "{{\(token)}}"
    }

    static let all = [
        DynamicValue(token: "now", title: String(localized: "Current date and time")),
        DynamicValue(token: "today", title: String(localized: "Today’s date")),
        DynamicValue(token: "uuid", title: String(localized: "Random ID")),
        DynamicValue(token: "number 1 100", title: String(localized: "Number from 1 to 100")),
        DynamicValue(token: "name", title: String(localized: "Person name")),
        DynamicValue(token: "path.id", title: String(localized: "Path parameter")),
        DynamicValue(token: "query.page", title: String(localized: "URL parameter")),
        DynamicValue(token: "body.order", title: String(localized: "Request field")),
        DynamicValue(token: "count", title: String(localized: "Number of this call")),
    ]
}
