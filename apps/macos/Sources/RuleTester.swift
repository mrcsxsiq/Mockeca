import SwiftUI

/// What the rule would do with a captured request, beside what was answered.
struct RuleTester: View {
    let model: RulesModel

    var body: some View {
        VStack(spacing: 0) {
            header
            if let trial = model.trial {
                HStack(spacing: 14) {
                    pane(Text("Original response"), Text(verbatim: String(trial.status)), trial.body ?? "")
                    received(trial)
                }
                .padding([.horizontal, .bottom], 16)
            } else {
                Text("Send a request from the app to try the rule on it.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(.background.secondary)
    }

    private var header: some View {
        HStack(spacing: 10) {
            Text("Test with").fontWeight(.semibold)
            Picker("Test with", selection: Binding(
                get: { model.tried },
                set: { request in
                    if let request {
                        Task { await model.pick(request) }
                    }
                }
            )) {
                ForEach(model.samples) { sample in
                    Text(verbatim: sample.title).tag(UInt64?.some(sample.id))
                }
            }
            .labelsHidden()
            .frame(maxWidth: 320)
            .fixedSize(horizontal: true, vertical: false)
            .disabled(model.samples.isEmpty)
            if let trial = model.trial {
                verdict(trial)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
    }

    private func verdict(_ trial: RuleTrial) -> some View {
        let text = trial.mismatch?.text ?? (model.draft?.enabled == false
            ? String(localized: "Rule matches, but it is off")
            : String(localized: "Rule matches"))
        return Text(verbatim: text)
            .foregroundStyle(trial.mismatch == nil ? Color.orange : Color.secondary)
            .lineLimit(1)
            .help(text)
    }

    private func received(_ trial: RuleTrial) -> some View {
        let title = Text("The app receives")
        let matched = trial.mismatch == nil
        if trial.stops {
            let note = String(localized: "Opens the breakpoint popup.\nThe app waits until you continue.")
            return pane(title, Text("Stopped"), note, matched: matched)
        }
        let status = trial.drops ? String(localized: "Failed") : String(trial.resultStatus)
        let waited = String(trial.waitMs / 1000)
        let after = trial.waitMs > 0 ? Text("\(status) after \(waited) s") : Text(verbatim: status)
        let body = trial.drops ? String(localized: "Network error, no status or body.") : trial.resultBody ?? ""
        return pane(title, after, body, matched: matched)
    }

    private func pane(_ title: Text, _ status: Text, _ body: String, matched: Bool = false) -> some View {
        VStack(spacing: 0) {
            HStack {
                title.foregroundStyle(matched ? Color.orange : Color.secondary)
                Spacer()
                status.fontWeight(.bold)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            Divider()
            JSONTextView(
                text: .constant(jsonFormatted(text: body) ?? body),
                label: String(localized: "Body"),
                colored: true,
                editable: false
            )
        }
        .background(matched ? AnyShapeStyle(Color.orange.opacity(0.08)) : AnyShapeStyle(.background))
        .clipShape(RoundedRectangle(cornerRadius: 9))
        .overlay { RoundedRectangle(cornerRadius: 9).stroke(.quaternary) }
    }
}
