import SwiftUI

/// A response added to an endpoint (screen 19).
struct NewResponseView: View {
    @Bindable var model: EndpointsModel

    var body: some View {
        FormSheet(
            title: "New response",
            detail: Text(verbatim: endpoint),
            confirm: model.endpoint?.mode == .fixed ? "Save and use" : "Save",
            ready: model.newResponse.response != nil,
            problem: model.formProblem,
            cancel: { model.cancelForm() },
            done: { Task { await model.createResponse() } },
            fields: {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 10) {
                    GridRow {
                        Text("Name").gridColumnAlignment(.trailing)
                        TextField("Response name", text: $model.newResponse.name, prompt: Text("Response name"))
                            .labelsHidden()
                    }
                    GridRow {
                        Text("Type")
                        Picker("Type of response", selection: $model.newResponse.kind) {
                            ForEach(ContentKind.allCases) { kind in
                                Text(kind.title).tag(kind)
                            }
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                        .fixedSize()
                    }
                    if model.newResponse.kind == .json || model.newResponse.kind == .file {
                        GridRow {
                            Text("Status")
                            status
                        }
                    }
                    GridRow {
                        Text("Delay")
                        HStack(spacing: 10) {
                            Slider(value: delay, in: 0 ... 10000, step: 500)
                                .labelsHidden()
                                .accessibilityLabel("Delay")
                                .frame(width: 220)
                            ResponseEditor.delayName(model.newResponse.delayMs)
                                .monospacedDigit()
                        }
                    }
                }
            },
            content: {
                FormContent(model: model, kind: .response, form: $model.newResponse)
            }
        )
    }

    private var endpoint: String {
        guard let request = model.endpoint?.request else { return "" }
        return String(localized: "For \(request.method) \(request.path)")
    }

    private var delay: Binding<Double> {
        Binding(
            get: { Double(model.newResponse.delayMs) },
            set: { model.newResponse.delayMs = UInt64($0) }
        )
    }

    private var status: some View {
        HStack(spacing: 4) {
            TextField("Status", value: $model.newResponse.status, format: .number.grouping(.never))
                .labelsHidden()
                .monospacedDigit()
                .frame(width: 52)
            // A status that is none of these leaves them all unpicked.
            Picker("Common statuses", selection: $model.newResponse.status) {
                ForEach(ResponseForm.statuses, id: \.self) { code in
                    Text(verbatim: String(code)).tag(code)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
        }
    }
}
