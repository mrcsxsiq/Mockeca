import SwiftUI

/// What was said in one request, ready to be shown.
private struct Loaded {
    let row: TrafficRow.ID
    let details: ExchangeDetails
    let requestHeaders: [HeaderLine]
    let query: [HeaderLine]
    let responseHeaders: [HeaderLine]
    let serverHeaders: [HeaderLine]

    init(row: TrafficRow.ID, details: ExchangeDetails) {
        func lines(_ pairs: [NameValue]) -> [HeaderLine] {
            pairs.map { HeaderLine(name: $0.name, value: $0.value) }
        }
        self.row = row
        self.details = details
        requestHeaders = lines(details.request.headers)
        query = lines(details.query)
        responseHeaders = lines(details.response?.message.headers ?? [])
        serverHeaders = lines(details.server?.message.headers ?? [])
    }
}

enum InspectorTab {
    case request, response, timing, curl, mock
}

/// Mocking the response and choosing what comes next.
private extension InspectorView {
    /// What the app received of this request, once it has all of it.
    var response: AnswerDetails? {
        guard let loaded, loaded.row == row.id, row.duration != nil else { return nil }
        return loaded.details.response
    }

    /// Whether the response on screen is the one the server sent.
    var showsServer: Bool {
        tab == .response && ofServer && loaded?.details.server != nil
    }

    var mockTitle: String {
        String(localized: "Mock")
    }

    var mockThis: (() -> Void)? {
        guard response != nil else { return nil }
        return {
            Task {
                if await call.mockResponse(named: row.mockName, ofServer: showsServer) {
                    tab = .mock
                }
            }
        }
    }

    func setStop(_ breakpoint: Breakpoint, atResponse: Bool, enabled: Bool) {
        setBreakpoint(breakpoint.atResponse(atResponse), enabled)
    }
}

/// What the panel is read again for.
private struct Reading: Equatable {
    let row: TrafficRow
    let revision: Int
}

private enum Part {
    case body, headers, query
}

/// The details of one request, at the side of the table (SPEC section 7).
struct InspectorView: View {
    let row: TrafficRow
    /// Reads what was said in a request. Nil when nothing is remembered of it.
    let load: (TrafficRow) async -> ExchangeDetails?
    let close: () -> Void
    var actions = ProjectActions.none
    /// Changes when the project does, so that it is read again.
    var revision = 0
    var breakpoints: Set<Breakpoint> = []
    var setBreakpoint: (Breakpoint, Bool) -> Void = { _, _ in }

    /// Nil where the request cannot be sent again.
    var repeatRequest: (() -> Void)?
    /// Records what the server sent. `nil` when there is nothing of the server to record.
    var save: (() async -> Bool)?
    /// Makes a rule for requests like this one. `nil` for a host that is not read.
    var createRule: (() -> Void)?
    /// The request that was just saved.
    @State private var saved: TrafficRow.ID?

    @Binding var tab: InspectorTab
    @State private var call = NextCall()
    @State private var requestPart = Part.body
    @State private var responsePart = Part.body
    /// Shows what the server sent, and not what the app received.
    @State private var ofServer = false
    @State private var loaded: Loaded?
    /// Whether nothing is remembered of the request.
    @State private var forgotten = false
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            if let breakpoint = row.breakpoint {
                NextTimeBox(
                    call: call,
                    stops: breakpoints.sides(of: breakpoint),
                    setStop: { setStop(breakpoint, atResponse: $0, enabled: $1) },
                    mock: mockThis,
                    edit: { tab = .mock }
                )
                .padding(.horizontal, 12)
                .padding(.bottom, 12)
            }
            Divider()
            Picker("Inspect", selection: $tab) {
                Text("Request").tag(InspectorTab.request)
                Text("Response").tag(InspectorTab.response)
                Text("Timing").tag(InspectorTab.timing)
                Text(verbatim: "cURL").tag(InspectorTab.curl)
                // The dot says that a mock answers the next call.
                Text(verbatim: call.chosenMock == nil ? mockTitle : mockTitle + " •").tag(InspectorTab.mock)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            Divider()
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        // Again each time the row says something new, such as that the answer arrived, and when
        // the project changes.
        .task(id: Reading(row: row, revision: revision)) {
            if loaded?.row != row.id {
                ofServer = false
                forgotten = false
            }
            copied = false
            let details = await load(row)
            guard !Task.isCancelled else { return }
            loaded = details.map { Loaded(row: row.id, details: $0) }
            forgotten = details == nil
            call.actions = actions
            await call.load(row)
        }
        // What is typed in the mock is written once the typing pauses.
        .task(id: call.draft) {
            try? await Task.sleep(for: .milliseconds(600))
            guard !Task.isCancelled else { return }
            await call.save()
        }
        .onDisappear { Task { await call.save() } }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "\(row.method) \(row.path)")
                        .font(.headline)
                        .lineLimit(3)
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: [row.host, row.deviceText, row.timeText].compactMap(\.self).joined(separator: ", "))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                Button(action: close) {
                    Label("Hide details", systemImage: "xmark")
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .help("Hide details")
            }
            HStack {
                Button("Repeat") { repeatRequest?() }
                    .disabled(repeatRequest == nil)
                Button(saved == row.id ? "Saved" : "Save to project") {
                    let row = row.id
                    Task {
                        if await save?() == true {
                            saved = row
                        }
                    }
                }
                .disabled(save == nil || saved == row.id)
                Button("Create rule") { createRule?() }
                    .disabled(createRule == nil)
            }
        }
        .padding(12)
    }

    @ViewBuilder private var content: some View {
        if tab == .mock {
            MockTab(call: call, mock: mockThis)
        } else if let loaded, loaded.row == row.id {
            switch tab {
            case .request: request(loaded)
            case .response: response(loaded)
            case .timing: TimingView(row: row, details: loaded.details)
            case .curl: curl(loaded.details.curl)
            case .mock: EmptyView()
            }
        } else if forgotten {
            note(Text("The details of this request are no longer kept."))
        }
    }

    private func request(_ loaded: Loaded) -> some View {
        VStack(spacing: 0) {
            bar {
                Picker("Part of the request", selection: $requestPart) {
                    Text("Body").tag(Part.body)
                    Text("Headers").tag(Part.headers)
                    Text("Query").tag(Part.query)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                Spacer()
            }
            switch requestPart {
            case .body:
                contents(
                    loaded.details.request,
                    label: String(localized: "Received request"),
                    none: Text("This request has no body.")
                )
            case .headers:
                HeadersEditor(headers: .constant(loaded.requestHeaders), readOnly: true)
            case .query:
                HeadersEditor(headers: .constant(loaded.query), readOnly: true, empty: "No URL parameters.")
            }
        }
    }

    private func response(_ loaded: Loaded) -> some View {
        let server = ofServer ? loaded.details.server : nil
        let answer = server ?? loaded.details.response

        return VStack(spacing: 0) {
            bar {
                Picker("Part of the response", selection: $responsePart) {
                    Text("Body").tag(Part.body)
                    Text("Headers").tag(Part.headers)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                Spacer()
                if loaded.details.server != nil {
                    Picker("Which response to view", selection: $ofServer) {
                        Text("What the app received").tag(false)
                        Text("What the server sent").tag(true)
                    }
                    .labelsHidden()
                    .fixedSize()
                } else if let answer {
                    summary(answer)
                }
            }
            if let answer {
                if responsePart == .headers {
                    HeadersEditor(
                        headers: .constant(server == nil ? loaded.responseHeaders : loaded.serverHeaders),
                        readOnly: true
                    )
                } else {
                    let arriving = server == nil && row.duration == nil
                    contents(
                        answer.message,
                        label: String(localized: "Response"),
                        none: arriving
                            ? Text("The body is still arriving.")
                            : Text("The response came back with no body.")
                    )
                }
            } else {
                note(Text(verbatim: row.noAnswerText))
            }
        }
    }

    private func summary(_ answer: AnswerDetails) -> some View {
        let rest = [row.durationText, row.sizeText].filter { !$0.isEmpty }.joined(separator: ", ")
        return HStack(spacing: 4) {
            Text(verbatim: String(answer.status))
                .fontWeight(.semibold)
                .foregroundStyle(answer.status >= 400 ? Color(.failure) : .primary)
            Text(verbatim: rest).foregroundStyle(.secondary)
        }
        .font(.caption)
        .monospacedDigit()
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private func contents(_ message: MessageDetails, label: String, none: Text) -> some View {
        switch message.body {
        case let .text(text):
            JSONViewer(text: text, label: label)
        case .empty:
            note(none)
        case .binary:
            note(Text("This body is not text: \(TrafficRow.sizeText(bytes: message.size))."))
        case .notKept:
            note(Text("This body is no longer kept, or is too large to keep."))
        }
    }

    private func curl(_ command: String) -> some View {
        VStack(spacing: 0) {
            bar {
                Spacer()
                Button(copied ? "Copied" : "Copy") {
                    NSPasteboard.general.clearContents()
                    copied = NSPasteboard.general.setString(command, forType: .string)
                }
            }
            JSONViewer(text: command, label: String(localized: "cURL command"))
        }
    }

    private func bar(@ViewBuilder _ contents: () -> some View) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8, content: contents)
                .controlSize(.small)
                .padding(.horizontal, 10)
                .frame(height: 34)
            Divider()
        }
    }

    private func note(_ text: Text) -> some View {
        text
            .foregroundStyle(.secondary)
            .textSelection(.enabled)
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
