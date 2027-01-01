import SwiftUI

/// The mode an endpoint responds in, as the picker has it.
enum ModeKind: CaseIterable, Identifiable {
    case fixed, sequence, random

    var id: Self {
        self
    }

    init(_ mode: RespondMode) {
        switch mode {
        case .fixed: self = .fixed
        case .sequence: self = .sequence
        case .random: self = .random
        }
    }

    var title: LocalizedStringKey {
        switch self {
        case .fixed: "Fixed"
        case .sequence: "Sequence"
        case .random: "Random"
        }
    }
}

/// One step after the other.
struct SequenceEditor: View {
    let mocks: [MockChoice]
    /// What was saved from the server, which a step may name.
    var recorded: [MockChoice] = []
    let steps: [SequenceStep]
    let restarts: Bool
    let change: (_ steps: [SequenceStep], _ restarts: Bool) -> Void
    /// Goes back to the first step.
    let restart: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(steps.enumerated()), id: \.offset) { index, step in
                row(index, step)
            }
            Button("Add step", systemImage: "plus") {
                let answer = mocks.first?.id ?? Self.server
                change(steps + [SequenceStep(answer: answer, times: 1)], restarts)
            }
            .buttonStyle(.borderless)
            VStack(alignment: .leading, spacing: 4) {
                Text("At the end").foregroundStyle(.secondary)
                Picker("At the end", selection: Binding(get: { restarts }, set: { change(steps, $0) })) {
                    Text("Stay on the last step").tag(false)
                    Text("Start over").tag(true)
                }
                .labelsHidden()
            }
            Button("Restart sequence", action: restart)
                .help("The next call is the first step again")
        }
    }

    /// What a step says to pass the call to the server.
    static let server = "real"

    private func row(_ index: Int, _ step: SequenceStep) -> some View {
        HStack(spacing: 4) {
            Text(verbatim: "\(index + 1)")
                .foregroundStyle(.secondary)
                .frame(width: 16, alignment: .trailing)
            Picker("Response for step \(index + 1)", selection: Binding(
                get: { step.answer },
                set: { replace(index, SequenceStep(answer: $0, times: step.times)) }
            )) {
                ForEach(mocks, id: \.id) { mock in
                    Text(verbatim: mock.name).tag(mock.id)
                }
                Text("Real server").tag(Self.server)
                if !recorded.isEmpty {
                    Section("Recorded from the server") {
                        ForEach(recorded, id: \.id) { recording in
                            Text(verbatim: recording.name).tag(recording.id)
                        }
                    }
                }
            }
            .labelsHidden()
            TextField("How many times", value: Binding(
                get: { Int(step.times) },
                set: { replace(index, SequenceStep(answer: step.answer, times: UInt32(min(max($0, 1), 999)))) }
            ), format: .number)
                .labelsHidden()
                .textFieldStyle(.roundedBorder)
                .frame(width: 34)
            Text(step.times == 1 ? "time" : "times")
                .foregroundStyle(.secondary)
                .fixedSize()
            Button("Remove step", systemImage: "xmark") {
                change(steps.enumerated().filter { $0.offset != index }.map(\.element), restarts)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            // A sequence with no step is not one.
            .disabled(steps.count == 1)
        }
    }

    private func replace(_ index: Int, _ step: SequenceStep) {
        var changed = steps
        guard changed.indices.contains(index), changed[index] != step else { return }
        changed[index] = step
        change(changed, restarts)
    }
}

/// A percentage of the calls for each response.
struct RandomEditor: View {
    let mocks: [MockChoice]
    let shares: [Share]
    let change: ([Share]) -> Void

    @State private var typed: [String: Int]

    init(mocks: [MockChoice], shares: [Share], change: @escaping ([Share]) -> Void) {
        self.mocks = mocks
        self.shares = shares
        self.change = change
        _typed = State(initialValue: Self.percents(of: shares))
    }

    private static func percents(of shares: [Share]) -> [String: Int] {
        Dictionary(shares.map { ($0.answer, Int($0.percent)) }) { first, second in first + second }
    }

    /// The responses, in their order, and the server when a file gives it a share.
    private var answers: [String] {
        let real = shares.contains { $0.answer == SequenceEditor.server } ? [SequenceEditor.server] : []
        return mocks.map(\.id) + real
    }

    static func total(_ percents: [String: Int]) -> Int {
        percents.values.reduce(0, +)
    }

    /// What is written: the responses that have a share.
    static func shares(of percents: [String: Int], in order: [String]) -> [Share] {
        order.compactMap { answer in
            guard let percent = percents[answer], percent > 0 else { return nil }
            return Share(answer: answer, percent: UInt8(min(percent, 100)))
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(answers, id: \.self) { answer in
                row(answer)
            }
            summary
                .font(.caption)
                .fixedSize(horizontal: false, vertical: true)
        }
        .onChange(of: shares) { _, shares in typed = Self.percents(of: shares) }
    }

    private func row(_ answer: String) -> some View {
        HStack(spacing: 6) {
            name(of: answer).lineLimit(1)
            Spacer(minLength: 0)
            TextField("Chance", value: Binding(
                get: { typed[answer] ?? 0 },
                set: { set(answer, to: $0) }
            ), format: .number)
                .labelsHidden()
                .textFieldStyle(.roundedBorder)
                .multilineTextAlignment(.trailing)
                .frame(width: 48)
            Text(verbatim: "%").foregroundStyle(.secondary)
        }
    }

    private func name(of answer: String) -> Text {
        if let mock = mocks.first(where: { $0.id == answer }) {
            return Text(verbatim: mock.name)
        }
        return Text("Real server")
    }

    private var summary: Text {
        let total = Self.total(typed)
        if total > 100 {
            return Text("Totals \(total)%. It must be 100% or less.").foregroundStyle(.red)
        }
        if total < 100 {
            return Text("Totals \(total)%. The rest goes to the real server.").foregroundStyle(.secondary)
        }
        return Text("Totals 100%").foregroundStyle(.secondary)
    }

    /// Kept on the screen whatever it adds up to, and written when it can be.
    private func set(_ answer: String, to percent: Int) {
        typed[answer] = min(max(percent, 0), 100)
        if Self.total(typed) <= 100 {
            change(Self.shares(of: typed, in: answers))
        }
    }
}
