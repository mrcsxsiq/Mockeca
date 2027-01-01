import SwiftUI

extension RuleField: CaseIterable {
    public static var allCases: [RuleField] {
        [.status, .responseBody, .requestBody, .requestHeader, .query, .pathParam, .cookie, .call]
    }

    var title: LocalizedStringKey {
        switch self {
        case .status: "Response status"
        case .responseBody: "Response body"
        case .requestBody: "Request body"
        case .requestHeader: "Request header"
        case .query: "Query parameter"
        case .pathParam: "Path parameter"
        case .cookie: "Cookie"
        case .call: "Call number"
        }
    }

    /// Whether it says which header, parameter or cookie.
    var takesName: Bool {
        switch self {
        case .requestHeader, .query, .pathParam, .cookie: true
        case .status, .responseBody, .requestBody, .call: false
        }
    }
}

extension RuleOp: CaseIterable {
    public static var allCases: [RuleOp] {
        [.is, .isNot, .contains, .greaterThan, .lessThan, .exists, .notExists, .matches]
    }

    var title: String {
        switch self {
        case .is: String(localized: "is")
        case .isNot: String(localized: "is not")
        case .contains: String(localized: "contains")
        case .greaterThan: String(localized: "greater than")
        case .lessThan: String(localized: "less than")
        case .exists: String(localized: "exists")
        case .notExists: String(localized: "does not exist")
        case .matches: String(localized: "matches regex")
        }
    }

    var takesValue: Bool {
        self != .exists && self != .notExists
    }
}

extension RuleDraft.Kind {
    var title: LocalizedStringKey {
        switch self {
        case .setStatus: "Set status to"
        case .replaceBody: "Replace body with"
        case .changeField: "Change JSON field"
        case .wait: "Wait seconds"
        case .drop: "Drop connection"
        case .breakpoint: "Stop at breakpoint"
        }
    }
}

extension RuleDraft.Problem {
    var text: LocalizedStringKey {
        switch self {
        case .path: "Type a path, such as /v1/*. The rule is saved once it has one."
        case .name: "Name the header, parameter or cookie. The rule is saved once it has a name."
        case .status: "A status goes from 100 to 599. The rule is saved once it does."
        }
    }
}

extension RuleDetails: Identifiable {
    /// The requests it looks at.
    var scope: String {
        guard let method else { return String(localized: "Any method \(path)") }
        return "\(method) \(path)"
    }

    /// What it does, in one sentence.
    var sentence: String {
        var when = ""
        for condition in conditions {
            let part = condition.words
            if when.isEmpty {
                when = part
            } else if condition.startsGroup {
                when = String(localized: "\(when) or \(part)")
            } else {
                when = String(localized: "\(when) and \(part)")
            }
        }
        let then = actions.map(\.words).joined(separator: ", ")
        return when.isEmpty ? String(localized: "Always \(then)") : String(localized: "If \(when), \(then)")
    }
}

extension RuleCondition {
    var words: String {
        let compared = comparison.takesValue ? "\(comparison.title) \(value)" : comparison.title
        // "status 200" reads better than "status is 200".
        let short = comparison == .is ? value : compared
        switch field {
        case .status: return String(localized: "status \(short)")
        case .call: return String(localized: "call \(short)")
        case .responseBody: return String(localized: "response body \(compared)")
        case .requestBody: return String(localized: "request body \(compared)")
        case .requestHeader, .query, .pathParam, .cookie: return "\(name) \(compared)"
        }
    }
}

extension RuleAction {
    var words: String {
        switch self {
        case let .setStatus(status): String(localized: "returns \(String(status))")
        case .replaceBody: String(localized: "replaces the body")
        case let .changeField(path, _): String(localized: "changes \(path)")
        case let .wait(seconds): String(localized: "waits \(String(seconds)) s")
        case .drop: String(localized: "drops the connection")
        case .breakpoint: String(localized: "stops at the breakpoint")
        }
    }
}

extension Mismatch {
    var text: String {
        switch self {
        case let .method(method): String(localized: "No match: the method is \(method)")
        case let .path(path): String(localized: "No match: the path is \(path)")
        case let .status(status): String(localized: "No match: the status is \(String(status))")
        case let .call(call): String(localized: "No match: this is call \(String(call))")
        case let .header(name): String(localized: "No match: the header \(name) does not match")
        case let .parameter(name): String(localized: "No match: the parameter \(name) does not match")
        case let .cookie(name): String(localized: "No match: the cookie \(name) does not match")
        case .body: String(localized: "No match: the body does not match")
        }
    }
}
