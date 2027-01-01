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
            .width(110)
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
        case .waiting, .held, .gaveUp, .answered, .mocked, .failed:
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
            Text("Held").fontWeight(.semibold).foregroundStyle(.blue)
        case .gaveUp:
            Text("Gave up").foregroundStyle(.red).help("The app closed the connection while held")
        case let .answered(status), let .mocked(status):
            Text(verbatim: String(status))
                .fontWeight(.semibold)
                .foregroundStyle(status >= 400 ? AnyShapeStyle(.red) : AnyShapeStyle(.primary))
        case let .failed(reason):
            Text("Failed").foregroundStyle(.red).help(reason)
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
                .foregroundStyle(isSet ? AnyShapeStyle(.blue) : AnyShapeStyle(.quaternary))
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
        case .mocked:
            Text("Your JSON")
                .font(.callout.weight(.medium))
                .foregroundStyle(.orange)
                .padding(.horizontal, 6)
                .background(.orange.opacity(0.15), in: RoundedRectangle(cornerRadius: 5))
                .help("The server was not called")
        case .waiting, .held, .gaveUp, .failed, .notRead, .readFromNowOn:
            EmptyView()
        }
    }
}
