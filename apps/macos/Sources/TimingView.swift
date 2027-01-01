import SwiftUI

/// Where the time of a request went, and what is known of it.
struct TimingView: View {
    let row: TrafficRow
    let details: ExchangeDetails

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(TimingBar.bars(details.phases)) { bar in
                    line(bar)
                }
                Divider().padding(.top, 10)
                ForEach(row.facts(details)) { fact in
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Text(verbatim: fact.name)
                            .foregroundStyle(.secondary)
                            .frame(width: 110, alignment: .leading)
                        Text(verbatim: fact.value)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .padding(.vertical, 6)
                    .accessibilityElement(children: .combine)
                    Divider()
                }
            }
            .padding(12)
        }
    }

    private func line(_ bar: TimingBar) -> some View {
        HStack(spacing: 10) {
            Text(verbatim: bar.name).frame(width: 80, alignment: .leading)
            GeometryReader { space in
                RoundedRectangle(cornerRadius: 3)
                    .fill(color(of: bar.kind))
                    .frame(width: max(2, space.size.width * bar.length))
                    .offset(x: min(space.size.width - 2, space.size.width * bar.start))
            }
            .frame(height: 10)
            Text(verbatim: bar.time)
                .foregroundStyle(.secondary)
                .monospacedDigit()
                .frame(width: 62, alignment: .trailing)
        }
        .frame(height: 26)
        .accessibilityElement(children: .combine)
    }

    private func color(of kind: PhaseKind) -> Color {
        switch kind {
        case .wait: .accentColor
        case .held, .mockeca, .delay: Color(.simulated)
        default: .secondary
        }
    }
}
