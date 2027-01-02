import SwiftUI

struct RuleList: View {
    let model: RulesModel

    @State private var removing: RuleDetails?

    var body: some View {
        VStack(spacing: 0) {
            list
            Divider()
            Text("The first matching rule wins. It acts on the response chosen for the endpoint, real or mock.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
        }
    }

    private var list: some View {
        List(selection: Binding(
            get: { model.selected },
            set: { id in Task { await model.select(id) } }
        )) {
            ForEach(model.rules) { rule in
                row(rule)
                    .tag(rule.id)
                    .listRowSeparator(.hidden)
                    .contextMenu {
                        Button("Move Up") { Task { await model.move(rule.id, by: -1) } }
                            .disabled(rule.id == model.rules.first?.id)
                        Button("Move Down") { Task { await model.move(rule.id, by: 1) } }
                            .disabled(rule.id == model.rules.last?.id)
                        Divider()
                        Button("Delete Rule…", role: .destructive) { removing = rule }
                    }
            }
            .onMove { offsets, destination in
                Task { await model.move(from: offsets, to: destination) }
            }
        }
        .onDeleteCommand { removing = model.rules.first { $0.id == model.selected } }
        .confirmationDialog(
            "Delete this rule?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { rule in
            Button("Delete", role: .destructive) { Task { await model.remove(rule.id) } }
        } message: { rule in
            Text("\(rule.name) is removed from the project.")
        }
    }

    private func row(_ rule: RuleDetails) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Toggle(isOn: Binding(get: { rule.enabled }, set: { _ in Task { await model.toggle(rule.id) } })) {
                Text("Use \(rule.name)")
            }
            .toggleStyle(.checkbox)
            .labelsHidden()
            .tint(.orange)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: rule.name)
                    .fontWeight(.semibold)
                    .lineLimit(2)
                Text(verbatim: rule.scope)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Text(verbatim: rule.sentence)
                    .font(.caption)
                    .foregroundStyle(rule.enabled ? Color.orange : Color.secondary)
                    .lineLimit(3)
            }
            .accessibilityElement(children: .combine)
        }
        .padding(.vertical, 4)
    }
}
