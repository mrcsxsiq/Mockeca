import SwiftUI

/// Who answers the next call like this one, where it stops and how long it takes.
struct NextTimeBox: View {
    let call: NextCall
    let stops: StopSides
    let setStop: (_ atResponse: Bool, _ enabled: Bool) -> Void
    /// Makes a mock of the visible response. Nil when there is none.
    let mock: (() -> Void)?
    let edit: () -> Void

    private var mocked: Bool {
        call.chosenMock != nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 8) {
                Text("Next time")
                    .fontWeight(.semibold)
                    .foregroundStyle(mocked ? Color(.simulated) : .primary)
                Picker("Next time", selection: answer) {
                    ForEach(AnswerOption.all(call.next)) { option in
                        Text(verbatim: option.title).tag(option.answer)
                    }
                }
                .labelsHidden()
                .frame(maxWidth: .infinity, alignment: .leading)
                if mocked {
                    Button("Edit", action: edit)
                } else {
                    Button("Mock") { mock?() }
                        .buttonStyle(.borderedProminent)
                        .disabled(mock == nil)
                }
            }
            HStack(spacing: 6) {
                Text("Stop at")
                Toggle("Request", isOn: stop(atResponse: false))
                    .accessibilityLabel("Stop at request")
                Toggle("Response", isOn: stop(atResponse: true))
                    .accessibilityLabel("Stop at response")
                Spacer()
                Picker("Delay", selection: delay) {
                    ForEach(Delays.all(including: call.next?.delayMs ?? 0), id: \.self) { milliseconds in
                        Text(verbatim: Delays.title(milliseconds)).tag(milliseconds)
                    }
                }
                .labelsHidden()
                .fixedSize()
            }
            .toggleStyle(.button)
        }
        .padding(10)
        .background(
            mocked ? Color(.simulated).opacity(0.12) : Color.secondary.opacity(0.08),
            in: RoundedRectangle(cornerRadius: 10)
        )
    }

    private var answer: Binding<NextAnswer> {
        Binding(get: { call.answer }, set: { answer in Task { await call.choose(answer) } })
    }

    private var delay: Binding<UInt64> {
        Binding(
            get: { call.next?.delayMs ?? 0 },
            set: { milliseconds in Task { await call.setDelay(milliseconds) } }
        )
    }

    private func stop(atResponse: Bool) -> Binding<Bool> {
        Binding(
            get: { atResponse ? stops.response : stops.request },
            set: { setStop(atResponse, $0) }
        )
    }
}
