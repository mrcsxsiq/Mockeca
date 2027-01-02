import Foundation

/// A line of the traffic table: a request to a host that is read, or a host that is not.
struct TrafficRow: Identifiable, Equatable {
    enum Outcome: Equatable {
        case waiting
        /// Stopped at a breakpoint.
        case held
        /// The app closed the connection while the request was held.
        case gaveUp
        case answered(Int)
        /// Simulated: by a mock, a rule, a scenario or the JSON the user typed.
        case mocked(Int, AnsweredBy)
        /// The connection was closed with no answer, on purpose.
        case dropped(AnsweredBy)
        /// Kept without an answer, on purpose.
        case stalled(AnsweredBy)
        case failed(String)
        case notRead
        /// The app did not accept the certificate it was shown for the host (SPEC section 13).
        /// `trusted` says that the device accepted it for other requests, so the app pins.
        case refused(trusted: Bool)
        /// The user asked to read the host; it applies to its next connection.
        case readFromNowOn
    }

    var id: Int
    /// What the engine calls this request. A host that is not read has none.
    var request: UInt64?
    let time: Date
    let method: String
    let host: String
    let path: String
    var outcome: Outcome
    /// The port of this Mac it arrived at. A host that is not read has none.
    var via: UInt16?
    /// The name of the device it came from; none for this Mac.
    var device: String?
    /// The address of the device of the network that sent it.
    var from: String?
    /// Milliseconds until the app had the whole answer.
    var duration: UInt64?
    /// Bytes of the body of the answer, as they went.
    var size: UInt64?
    var contentType: String?

    /// Where a breakpoint for requests like this one goes. A host that is not read has none.
    var breakpoint: Breakpoint? {
        method.isEmpty ? nil : Breakpoint(method: method, host: host, path: String(path.prefix { $0 != "?" }))
    }
}

/// A host that refused the certificate, and when.
struct Refusal: Equatable {
    let host: String
    let time: Date
}
