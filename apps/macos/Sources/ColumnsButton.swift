import SwiftUI

/// What the table shows: check a column to show it, drag to reorder.
struct ColumnsButton: View {
    let state: TrafficViewState
    @State private var shown = false

    var body: some View {
        Button("Columns", systemImage: "rectangle.split.3x1") { shown.toggle() }
            .help("Choose columns")
            .popover(isPresented: $shown, arrowEdge: .bottom) {
                ColumnList(state: state)
            }
    }
}

private struct ColumnList: View {
    let state: TrafficViewState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Columns").font(.headline)
                Text("Check what to show and drag to reorder")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            List {
                ForEach(state.layout.columns) { column in
                    ColumnRow(state: state, column: column)
                }
                .onMove { state.layout.move(from: $0, to: $1) }
            }
            .frame(height: 280)
            Divider()
            Button("Restore default") { state.layout = .standard }
                .buttonStyle(.link)
        }
        .padding(12)
        .frame(width: 272)
    }
}

/// The buttons move a column without dragging, by keyboard too.
private struct ColumnRow: View {
    let state: TrafficViewState
    let column: ColumnLayout.Column

    var body: some View {
        let name = column.id.title
        HStack {
            Image(systemName: "line.3.horizontal")
                .foregroundStyle(.tertiary)
                .accessibilityHidden(true)
            Toggle(name, isOn: Binding(get: { column.shown }, set: { _ in state.layout.toggle(column.id) }))
                .disabled(!column.id.canHide)
            Spacer()
            Button("Move \(name) up", systemImage: "chevron.up") { state.layout.move(column.id, by: -1) }
                .disabled(column.id == state.layout.columns.first?.id)
            Button("Move \(name) down", systemImage: "chevron.down") { state.layout.move(column.id, by: 1) }
                .disabled(column.id == state.layout.columns.last?.id)
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
    }
}
