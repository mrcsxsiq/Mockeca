import AppKit
import SwiftUI

/// What the proxy did with each request, and why.
struct LogView: View {
    @Bindable var model: LogModel
    var export: () -> Void = {}

    var body: some View {
        if model.entries.isEmpty {
            ContentUnavailableView(
                "Nothing logged yet",
                systemImage: "terminal",
                description: Text("What the proxy does with each request appears here, step by step.")
            )
        } else {
            HSplitView {
                VStack(spacing: 0) {
                    filters
                    Divider()
                    lines
                }
                .frame(minWidth: 480, maxWidth: .infinity)
                detail
                    .frame(minWidth: 320, idealWidth: 440, maxWidth: 560, maxHeight: .infinity)
            }
        }
    }

    private var filters: some View {
        HStack {
            Picker("Level", selection: $model.level) {
                Text("All \(model.entries.count)").tag(LogEntry.Level?.none)
                Text("Info \(model.count(.info))").tag(LogEntry.Level?.some(.info))
                Text("Warnings \(model.count(.warning))").tag(LogEntry.Level?.some(.warning))
                Text("Errors \(model.count(.error))").tag(LogEntry.Level?.some(.error))
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            Spacer()
            Button("Export .log", action: export)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private var lines: some View {
        List(selection: $model.selected) {
            ForEach(model.shown) { entry in
                HStack(spacing: 14) {
                    Text(verbatim: entry.timeText).monospacedDigit().foregroundStyle(.secondary)
                    Text(verbatim: entry.levelText)
                        .fontWeight(entry.level == .info ? .regular : .semibold)
                        .foregroundStyle(Self.color(of: entry.level))
                        .frame(width: 40, alignment: .leading)
                    Text(verbatim: entry.summary).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 8)
                    Text(verbatim: entry.durationText).monospacedDigit().foregroundStyle(.secondary)
                }
                .padding(.vertical, 3)
                .listRowSeparator(.hidden)
                .accessibilityElement(children: .combine)
                .tag(entry.id)
            }
        }
        .listStyle(.inset)
    }

    @ViewBuilder
    private var detail: some View {
        if let entry = model.current {
            LogDetail(model: model, entry: entry)
                .id(entry.id)
        } else {
            ContentUnavailableView(
                "No line selected",
                systemImage: "list.bullet",
                description: Text("Select a line to see why it happened.")
            )
        }
    }

    private static func color(of level: LogEntry.Level) -> Color {
        switch level {
        case .info: .secondary
        case .warning: .orange
        case .error: .red
        }
    }
}

/// Why a line happened, step by step, and the request as a command.
private struct LogDetail: View {
    let model: LogModel
    let entry: LogEntry
    @State private var curl: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(verbatim: entry.title).font(.title3.weight(.semibold)).textSelection(.enabled)
                    Text(verbatim: entry.why).foregroundStyle(.secondary).textSelection(.enabled)
                    if let fix = entry.fixText {
                        Button(fix) { model.fix() }
                            .buttonStyle(.borderedProminent)
                            .disabled(entry.fixed)
                    }
                    if let request = entry.request {
                        Text("Step by step")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                        steps(of: request)
                    }
                }
                .padding(18)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            if let curl {
                Divider()
                command(curl)
            }
        }
        // The command is made once the request has left, and again when its answer arrives.
        .task(id: entry.request?.end) {
            guard let request = entry.request else { return }
            curl = await model.actions.curl(request.id)
        }
    }

    private func steps(of request: LogEntry.Request) -> some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 9) {
            ForEach(request.lines) { line in
                GridRow {
                    Text(verbatim: TrafficRow.durationText(milliseconds: line.after))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .gridColumnAlignment(.trailing)
                    Circle()
                        .fill(Self.color(of: line.tone))
                        .frame(width: 8, height: 8)
                        .accessibilityHidden(true)
                    Text(verbatim: line.text(of: request, from: entry.device))
                        .textSelection(.enabled)
                }
            }
        }
    }

    private func command(_ curl: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(verbatim: "cURL").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                Spacer()
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(curl, forType: .string)
                }
            }
            ScrollView {
                Text(verbatim: curl)
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: 110)
        }
        .padding(18)
        .background(.quaternary.opacity(0.4))
    }

    private static func color(of tone: LogEntry.Line.Tone) -> Color {
        switch tone {
        case .plain: .secondary.opacity(0.4)
        case .simulated: .orange
        case .error: .red
        }
    }
}
