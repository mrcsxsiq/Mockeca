import SwiftUI

/// The requests, newest first.
struct TrafficTable: View {
    let capture: Capture

    var body: some View {
        Table(capture.traffic.rows.reversed()) {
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
        case .waiting, .answered, .failed:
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
        case let .answered(status):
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
