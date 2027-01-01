import SwiftUI

/// What the server answered once. It is only read: to change it, it is made a response.
struct RecordingView: View {
    let model: EndpointsModel
    let recording: RecordingInfo
    let details: RecordingDetails

    private enum Part {
        case body, headers, request
    }

    @State private var part = Part.body

    var body: some View {
        VStack(spacing: 0) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    title
                    Spacer()
                    buttons
                }
                VStack(alignment: .leading, spacing: 8) {
                    title
                    HStack(spacing: 10) { buttons }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(12)
            Divider()
            Picker("Part of the recording", selection: $part) {
                Text("Body").tag(Part.body)
                Text("Headers").tag(Part.headers)
                Text("Saved request").tag(Part.request)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(10)
            Divider()
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    private var title: some View {
        Text("\(String(recording.status)), recorded \(EndpointsModel.when(recording.recordedAtMs))")
            .font(.title3.weight(.semibold))
            .lineLimit(1)
            .textSelection(.enabled)
    }

    @ViewBuilder private var buttons: some View {
        Button("Edit as mock") { Task { await model.editRecording() } }
            .fixedSize()
        if model.endpoint?.mode == .fixed {
            Button("Use this response") { Task { await model.useRecording() } }
                .buttonStyle(.borderedProminent)
                .fixedSize()
        }
    }

    @ViewBuilder private var content: some View {
        switch part {
        case .body:
            if let body = details.body {
                JSONViewer(text: body, label: String(localized: "Recorded body"))
                    .id(recording.id)
            } else {
                Text("The response has no body.")
                    .foregroundStyle(.secondary)
                    .padding(20)
            }
        case .headers:
            HeadersEditor(
                headers: .constant(details.headers.map { HeaderLine(name: $0.name, value: $0.value) }),
                readOnly: true
            )
        case .request:
            JSONViewer(text: details.request, label: String(localized: "Saved request"))
                .id(recording.id)
        }
    }
}
