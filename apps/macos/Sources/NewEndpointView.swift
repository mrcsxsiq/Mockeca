import SwiftUI

/// An endpoint the server does not have (screen 18).
struct NewEndpointView: View {
    @Bindable var model: EndpointsModel

    var body: some View {
        FormSheet(
            title: "New endpoint",
            detail: Text("It does not need to exist on the server. When the app calls it, Mockeca answers."),
            confirm: "Create endpoint",
            ready: model.newEndpoint.pathIsValid && model.newEndpoint.response != nil,
            problem: model.formProblem,
            cancel: { model.cancelForm() },
            done: { Task { await model.createEndpoint() } },
            fields: {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 10) {
                    GridRow {
                        Text("Path").gridColumnAlignment(.trailing)
                        HStack(spacing: 6) {
                            Picker("Method", selection: $model.newEndpoint.method) {
                                ForEach(ResponseForm.methods, id: \.self) { method in
                                    Text(verbatim: method).tag(method)
                                }
                            }
                            .labelsHidden()
                            .fixedSize()
                            TextField("Path", text: $model.newEndpoint.path)
                                .labelsHidden()
                                .monospaced()
                        }
                        // The fields take the width of the sheet.
                        .frame(width: Self.fields)
                    }
                    GridRow {
                        Text("Test with")
                        HStack(spacing: 10) {
                            TextField("Test with", text: $model.newEndpoint.test, prompt: Text("A path to try"))
                                .labelsHidden()
                                .monospaced()
                            match.fixedSize()
                        }
                        .frame(width: Self.fields, alignment: .leading)
                    }
                    GridRow {
                        Color.clear.gridCellUnsizedAxes([.horizontal, .vertical])
                        Text("Use :name for a segment that changes and * for anything.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    GridRow {
                        Text("Response")
                        HStack(spacing: 10) {
                            TextField("Response name", text: $model.newEndpoint.name, prompt: Text("Response name"))
                                .labelsHidden()
                            Text("Status").foregroundStyle(.secondary)
                            TextField("Status", value: $model.newEndpoint.status, format: .number.grouping(.never))
                                .labelsHidden()
                                .monospacedDigit()
                                .frame(width: 52)
                        }
                    }
                }
            },
            content: {
                FormContent(model: model, kind: .endpoint, form: $model.newEndpoint)
            }
        )
    }

    private static let fields: CGFloat = 520

    @ViewBuilder private var match: some View {
        let form = model.newEndpoint
        if !form.test.isEmpty {
            if let found = pathMatch(pattern: form.path, path: form.test) {
                Text(verbatim: Self.matched(found)).foregroundStyle(.tint)
            } else {
                Text("No match").foregroundStyle(.red)
            }
        }
    }

    /// Such as "Matches, id = 3".
    static func matched(_ found: [NameValue]) -> String {
        let values = found.map { "\($0.name) = \($0.value)" }
        return ([String(localized: "Matches")] + values).joined(separator: ", ")
    }
}
