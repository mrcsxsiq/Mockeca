import Foundation

/// A choice of the "Next time" box.
struct AnswerOption: Identifiable, Equatable {
    let answer: NextAnswer
    let title: String

    var id: NextAnswer {
        answer
    }

    /// Who can answer. With no project there are only the choices that every endpoint has.
    static func all(_ next: NextTime?) -> [AnswerOption] {
        let mocks = next?.mocks ?? []
        var options = [
            AnswerOption(answer: .unmatched, title: unmatched(next?.unmatched ?? .pass)),
            AnswerOption(answer: .real, title: String(localized: "Real server")),
        ]
        options += mocks.map { mock in
            let title = mock.status.map { "\(mock.name), \($0)" } ?? mock.name
            return AnswerOption(answer: .mock(id: mock.id), title: title)
        }
        // Once chosen, these are mocks of the endpoint, and listed as such.
        if !mocks.contains(where: { $0.name == "Server error" }) {
            options.append(AnswerOption(answer: .serverError, title: String(localized: "Server error, 500")))
        }
        if !mocks.contains(where: { $0.name == "Drop connection" }) {
            options.append(AnswerOption(answer: .noConnection, title: String(localized: "Drop connection")))
        }
        // Set up elsewhere: listed only while it is what answers.
        switch next?.answer {
        case .sequence: options.append(AnswerOption(answer: .sequence, title: String(localized: "Sequence")))
        case .random: options.append(AnswerOption(answer: .random, title: String(localized: "Random")))
        case .breakpoint: options.append(AnswerOption(answer: .breakpoint, title: String(localized: "Stop and ask")))
        default: break
        }
        return options
    }

    private static func unmatched(_ policy: UnmatchedPolicy) -> String {
        switch policy {
        case .pass: String(localized: "No mock (pass through)")
        case let .error(status): String(localized: "No mock (return error \(Int(status)))")
        case .drop: String(localized: "No mock (drop the connection)")
        case .breakpoint: String(localized: "No mock (stop and ask)")
        }
    }
}

/// The delays of the quick menu (SPEC section 4), with the one in use when it is another.
enum Delays {
    static func all(including current: UInt64) -> [UInt64] {
        Set([0, 500, 2000, 10000, current]).sorted()
    }

    static func title(_ milliseconds: UInt64) -> String {
        switch milliseconds {
        case 0: String(localized: "No delay")
        case let whole where whole % 1000 == 0: String(localized: "\(Int(whole / 1000)) s")
        default: TrafficRow.durationText(milliseconds: milliseconds)
        }
    }
}
