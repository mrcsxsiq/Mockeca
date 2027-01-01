import SwiftUI

/// The chosen rule: when it matches and what it then does.
struct RuleEditor: View {
    let model: RulesModel

    /// The width of the column of "When", "and" and "Then".
    private static let lead: CGFloat = 64

    var body: some View {
        if let shown = model.draft {
            editor(binding(to: shown))
                // Each rule has fields of its own, so that none keeps what another had.
                .id(shown.id)
        }
    }

    /// What a field of a rule that is gone writes late goes nowhere.
    private func binding(to shown: RuleDraft) -> Binding<RuleDraft> {
        Binding(
            get: { model.draft ?? shown },
            set: { changed in
                if model.draft?.id == changed.id {
                    model.draft = changed
                }
            }
        )
    }

    private func editor(_ draft: Binding<RuleDraft>) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                TextField("Rule name", text: draft.name)
                    .textFieldStyle(.plain)
                    .font(.title3.weight(.semibold))
                    .padding(.bottom, 4)
                if let problem = draft.wrappedValue.problem {
                    Text(problem.text)
                        .font(.caption)
                        .foregroundStyle(.red)
                } else if let refusal = model.refusal {
                    Text(verbatim: refusal)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
                scope(draft)
                ForEach(draft.conditions) { condition in
                    ConditionRow(
                        condition: condition,
                        first: condition.wrappedValue.id == draft.wrappedValue.conditions.first?.id,
                        lead: Self.lead,
                        remove: { draft.wrappedValue.conditions.removeAll { $0.id == condition.wrappedValue.id } }
                    )
                }
                Button("Add condition") { draft.wrappedValue.conditions.append(RuleDraft.Condition()) }
                    .padding(.leading, Self.lead + 8)
                ForEach(draft.actions) { action in
                    ActionRow(
                        action: action,
                        first: action.wrappedValue.id == draft.wrappedValue.actions.first?.id,
                        lead: Self.lead,
                        remove: { draft.wrappedValue.actions.removeAll { $0.id == action.wrappedValue.id } }
                    )
                }
                .padding(.top, 2)
                Button("Add action") { draft.wrappedValue.actions.append(RuleDraft.Action()) }
                    .padding(.leading, Self.lead + 8)
            }
            .padding(.horizontal, 24)
            .padding(.vertical, 16)
        }
    }

    private func scope(_ draft: Binding<RuleDraft>) -> some View {
        HStack(spacing: 8) {
            Text("When")
                .fontWeight(.semibold)
                .frame(width: Self.lead, alignment: .leading)
            Picker("Method", selection: draft.method) {
                Text("Any").tag("")
                ForEach(methods(with: draft.wrappedValue.method), id: \.self) { method in
                    Text(verbatim: method).tag(method)
                }
            }
            .labelsHidden()
            .fixedSize()
            TextField("Path, asterisks allowed", text: draft.path)
                .monospaced()
                .frame(maxWidth: 360)
        }
    }

    /// A method that was written by hand is offered too.
    private func methods(with current: String) -> [String] {
        let known = ResponseForm.methods
        return current.isEmpty || known.contains(current) ? known : known + [current]
    }
}

private struct ConditionRow: View {
    @Binding var condition: RuleDraft.Condition
    let first: Bool
    let lead: CGFloat
    let remove: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            join.frame(width: lead, alignment: .leading)
            Picker("What to look at", selection: $condition.field) {
                ForEach(RuleField.allCases, id: \.self) { field in
                    Text(field.title).tag(field)
                }
            }
            .labelsHidden()
            .fixedSize()
            if condition.field.takesName {
                TextField("Name", text: $condition.name)
                    .monospaced()
                    .frame(width: 130)
            }
            Picker("How to compare", selection: $condition.comparison) {
                ForEach(RuleOp.allCases, id: \.self) { comparison in
                    Text(verbatim: comparison.title).tag(comparison)
                }
            }
            .labelsHidden()
            .fixedSize()
            if condition.comparison.takesValue {
                TextField("Value", text: $condition.value)
                    .monospaced()
                    .frame(minWidth: 60, maxWidth: 160)
            }
            RemoveButton(label: "Remove condition", action: remove)
        }
    }

    @ViewBuilder private var join: some View {
        if first {
            Text("and").fontWeight(.semibold)
        } else {
            Picker("Join with the previous one", selection: $condition.startsGroup) {
                Text("and").tag(false)
                Text("or").tag(true)
            }
            .labelsHidden()
        }
    }
}

private struct ActionRow: View {
    @Binding var action: RuleDraft.Action
    let first: Bool
    let lead: CGFloat
    let remove: () -> Void

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Text(first ? "Then" : "and")
                .fontWeight(.semibold)
                .foregroundStyle(.orange)
                .frame(width: lead, height: 22, alignment: .leading)
            Picker("What to do", selection: $action.kind) {
                ForEach(RuleDraft.Kind.allCases, id: \.self) { kind in
                    Text(kind.title).tag(kind)
                }
            }
            .labelsHidden()
            .fixedSize()
            fields
            RemoveButton(label: "Remove action", action: remove)
        }
    }

    @ViewBuilder private var fields: some View {
        switch action.kind {
        case .setStatus:
            TextField("Status", value: $action.status, format: .number.grouping(.never))
                .monospaced()
                .frame(width: 70)
        case .replaceBody:
            JSONEditor(text: $action.body, label: String(localized: "New body"))
                .frame(height: 150)
                .frame(maxWidth: 520)
                .overlay { RoundedRectangle(cornerRadius: 6).stroke(.quaternary) }
        case .changeField:
            TextField("Field", text: $action.field, prompt: Text(verbatim: "items.0.price"))
                .monospaced()
                .frame(width: 150)
            Text("to").frame(height: 22)
            TextField("New value", text: $action.value)
                .monospaced()
                .frame(width: 120)
        case .wait:
            TextField("Seconds", value: $action.seconds, format: .number.grouping(.never))
                .monospaced()
                .frame(width: 70)
        case .drop, .breakpoint:
            EmptyView()
        }
    }
}

private struct RemoveButton: View {
    let label: LocalizedStringKey
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label(label, systemImage: "xmark")
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .help(label)
        .frame(height: 22)
    }
}
