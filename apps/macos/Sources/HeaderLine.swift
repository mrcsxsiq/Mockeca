import Foundation

/// One header of a message. A list of them keeps their order, and a name may repeat, so each
/// line is told apart by itself and not by its name.
struct HeaderLine: Identifiable, Equatable {
    let id = UUID()
    var name: String
    var value: String
}
