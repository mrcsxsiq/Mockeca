import SwiftUI

/// The sheet that writes the project for others.
struct ExportView: View {
    @Bindable var model: ExportModel
    let project: String
    let close: () -> Void
    var accessory = AnyView(EmptyView())

    var body: some View {
        FormSheet(
            title: "Export \(project)",
            detail: Text("For your team, for other tools or as documentation."),
            confirm: "Export…",
            ready: model.ready,
            problem: model.problem,
            cancel: close,
            done: {
                Task {
                    if await model.export() {
                        close()
                    }
                }
            },
            size: CGSize(width: 720, height: 600),
            accessory: accessory,
            footnote: "Tokens and hidden fields are exported as “(hidden)”.",
            fields: { EmptyView() },
            content: { content }
        )
    }

    private var content: some View {
        Grid(alignment: .topLeading, horizontalSpacing: 18, verticalSpacing: 22) {
            GridRow {
                Text("Format").foregroundStyle(.secondary).gridColumnAlignment(.trailing)
                Picker("Format", selection: $model.format) {
                    format("Mockeca folder", "The whole project, for your team to open or version in Git")
                        .tag(ExportFormat.folder)
                    format("HAR", "Only recorded requests and responses, to open in other tools")
                        .tag(ExportFormat.har)
                    format("OpenAPI", "Endpoints and response examples, to document the API")
                        .tag(ExportFormat.openApi)
                }
                .pickerStyle(.radioGroup)
                .labelsHidden()
            }
            GridRow {
                Text("Include").foregroundStyle(.secondary)
                VStack(alignment: .leading, spacing: 8) {
                    part(.recordings, "Recorded responses")
                    part(.mocks, "Mocks")
                    part(.rules, "Rules")
                    part(.scenarios, "Scenarios")
                }
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func format(_ name: LocalizedStringKey, _ detail: LocalizedStringKey) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name).fontWeight(.semibold)
            Text(detail).foregroundStyle(.secondary)
        }
        .padding(.bottom, 6)
    }

    private func part(_ part: ExportPart, _ name: LocalizedStringKey) -> some View {
        Toggle(name, isOn: Binding(get: { model.includes(part) }, set: { model.set(part, wanted: $0) }))
            .disabled(!model.offers(part))
    }
}

/// Import and export share a sheet.
enum Transfer {
    case importing, exporting
}

struct TransferPicker: View {
    @Binding var transfer: Transfer

    var body: some View {
        Picker("Direction", selection: $transfer) {
            Text("Import").tag(Transfer.importing)
            Text("Export").tag(Transfer.exporting)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
    }
}

/// Puts the sheet over the window.
struct TransferPresentation: ViewModifier {
    @Bindable var capture: Capture

    func body(content: Content) -> some View {
        content.sheet(isPresented: $capture.showingTransfer) {
            let project = capture.project ?? ""
            let picker = AnyView(TransferPicker(transfer: $capture.transfer))
            switch capture.transfer {
            case .importing:
                ImportView(model: capture.importer, project: project, close: close, accessory: picker)
            case .exporting:
                ExportView(model: capture.exporter, project: project, close: close, accessory: picker)
            }
        }
    }

    private func close() {
        capture.showingTransfer = false
    }
}
