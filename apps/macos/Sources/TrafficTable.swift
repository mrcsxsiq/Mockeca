import SwiftUI

/// The requests, newest first.
struct TrafficTable: View {
    let capture: Capture

    var body: some View {
        Table(capture.traffic.rows.reversed()) {
            TableColumn(Text(verbatim: "")) { row in
                if let breakpoint = row.breakpoint {
                    let set = capture.traffic.breakpoints.contains(breakpoint)
                    BreakpointButton(path: row.path, isSet: set) {
                        capture.setBreakpoint(breakpoint, enabled: !set)
                    }
                }
            }
            .width(20)
            TableColumn("Time") { row in
                Text(row.time, format: .dateTime.hour(.twoDigits(amPM: .omitted)).minute().second())
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }
            .width(70)
            TableColumn("Method") { row in
                Text(row.method).monospaced()
            }
            .width(70)
            TableColumn("Path") { row in
                PathCell(row: row) { capture.read(host: row.host) }
            }
            TableColumn("Status") { row in
                StatusCell(outcome: row.outcome)
            }
            .width(70)
            TableColumn("Answered by") { row in
                AnsweredByCell(outcome: row.outcome)
            }
            .width(min: 110, ideal: 150)
        }
    }
}

/// The path of a request and its host, or a host that is not read and what to do about it.
private struct PathCell: View {
    let row: TrafficRow
    let read: () -> Void

    var body: some View {
        switch row.outcome {
        case .notRead:
            HStack {
                Text(row.host)
                Text("Not read").foregroundStyle(.secondary)
                Button("Read", action: read)
                    .controlSize(.small)
                    .help("Decrypt \(row.host) from its next connection on")
            }
        case .readFromNowOn:
            HStack {
                Text(row.host)
                Text("Read from now on").foregroundStyle(.secondary)
            }
        case .waiting, .held, .gaveUp, .answered, .mocked, .dropped, .stalled, .failed:
            HStack {
                Text(row.path).truncationMode(.middle).layoutPriority(1)
                Text(row.host).foregroundStyle(.tertiary)
            }
            .lineLimit(1)
            .help("\(row.host)\(row.path)")
        }
    }
}

private struct StatusCell: View {
    let outcome: TrafficRow.Outcome

    var body: some View {
        switch outcome {
        case .waiting:
            Text("Waiting").foregroundStyle(.secondary)
        case .held:
            Text("Held").fontWeight(.semibold).foregroundStyle(Color.accentColor)
        case .gaveUp:
            Text("Gave up").foregroundStyle(Color(.failure)).help("The app closed the connection without an answer")
        case .dropped:
            Text("Dropped").foregroundStyle(Color(.failure))
                .help("The connection was closed with no answer, on purpose")
        case .stalled:
            Text("Waiting").foregroundStyle(.secondary).help("Never answered, on purpose")
        case let .answered(status), let .mocked(status, _):
            Text(verbatim: String(status))
                .fontWeight(.semibold)
                .foregroundStyle(status >= 400 ? AnyShapeStyle(Color(.failure)) : AnyShapeStyle(.primary))
        case let .failed(reason):
            Text("Failed").foregroundStyle(Color(.failure)).help(reason)
        case .notRead, .readFromNowOn:
            EmptyView()
        }
    }
}

/// The gutter of a row: a blue tag where requests like it are held.
private struct BreakpointButton: View {
    let path: String
    let isSet: Bool
    let toggle: () -> Void

    @State private var hovering = false

    var body: some View {
        Button(action: toggle) {
            Image(systemName: isSet || hovering ? "tag.fill" : "tag")
                .foregroundStyle(isSet ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.quaternary))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .accessibilityLabel(label)
        .help(label)
    }

    private var label: Text {
        isSet ? Text("Remove breakpoint from \(path)") : Text("Stop at \(path)")
    }
}

private struct AnsweredByCell: View {
    let outcome: TrafficRow.Outcome

    var body: some View {
        switch outcome {
        case .answered:
            Text("Server").foregroundStyle(.secondary)
        case let .mocked(_, author), let .dropped(author), let .stalled(author):
            SimulatedTag(author: author)
        case .waiting, .held, .gaveUp, .failed, .notRead, .readFromNowOn:
            EmptyView()
        }
    }
}

/// Anything simulated is orange, with what simulated it.
private struct SimulatedTag: View {
    let author: AnsweredBy

    var body: some View {
        name
            .font(.callout.weight(.medium))
            .lineLimit(1)
            .foregroundStyle(Color(.simulated))
            .padding(.horizontal, 6)
            .background(Color(.simulatedBackground), in: RoundedRectangle(cornerRadius: 5))
            .help(explanation)
    }

    private var name: Text {
        switch author {
        case .popup: Text("Your JSON")
        case let .mock(name), let .rule(name), let .scenario(name): Text(verbatim: name)
        case .noMock: Text("No mock")
        }
    }

    private var explanation: Text {
        switch author {
        case .popup: Text("The JSON you typed")
        case let .mock(name): Text("The mock \(name)")
        case let .rule(name): Text("The rule \(name)")
        case let .scenario(name): Text("The scenario \(name)")
        case .noMock: Text("The project has no mock for it")
        }
    }
}
