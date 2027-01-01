import SwiftUI

/// The popup of a request stopped before it goes to the server (SPEC section 6).
struct RequestPopup: View {
    let held: HeldRequest
    let actions: PopupActions
    let device: String?
    /// How many other requests wait behind this one.
    let waiting: Int

    @State private var model: PopupModel

    init(
        held: HeldRequest,
        device: String?,
        waiting: Int,
        actions: PopupActions,
        stopsAtResponse: Bool
    ) {
        self.held = held
        self.actions = actions
        self.device = device
        self.waiting = waiting
        _model = State(initialValue: PopupModel(held: held, actions: actions, stopsAtResponse: stopsAtResponse))
    }

    /// It changes while the popup is open, and what was typed stays.
    private var gaveUp: Bool {
        held.gaveUp
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            HStack(alignment: .top, spacing: 12) {
                Group {
                    if gaveUp {
                        gaveUpNote
                    } else if model.response != nil {
                        ResponsePane(model: model)
                    } else {
                        RequestPane(model: model)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                ReadyList(model: model)
                    .frame(width: 230)
                    .disabled(gaveUp)
            }
            .padding(EdgeInsets(top: 14, leading: 20, bottom: 0, trailing: 12))
            footer
        }
        .frame(width: 740, height: 580)
        // Only a decision closes it: a request must not stay held with nothing on screen.
        .interactiveDismissDisabled()
        .onExitCommand { model.back() }
        .task { await model.load() }
    }

    private var header: some View {
        VStack(spacing: 14) {
            HStack(alignment: .top, spacing: 11) {
                Image(systemName: "tag.fill")
                    .foregroundStyle(gaveUp ? Color.secondary : .blue)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "\(model.held.method) \(model.held.breakpoint.path)")
                        .font(.title3.weight(.semibold))
                        .lineLimit(2)
                        .truncationMode(.middle)
                        .accessibilityAddTraits(.isHeader)
                    Text("\(device ?? model.held.host), before it goes to the server")
                        .foregroundStyle(.secondary)
                }
                Spacer()
                VStack(alignment: .trailing, spacing: 2) {
                    Text("\(Text(model.held.since, style: .relative)) ago")
                        .fontWeight(.semibold)
                        .monospacedDigit()
                        .foregroundStyle(.blue)
                    if waiting > 0 {
                        Text("^[\(waiting) more request](inflect: true) waiting")
                            .foregroundStyle(.secondary)
                    }
                }
            }
            path
        }
        .padding(EdgeInsets(top: 16, leading: 20, bottom: 14, trailing: 20))
        .background(.quaternary.opacity(0.5))
    }

    /// Where the request is, on its way from the app and back.
    private var path: some View {
        let answerer = model.answerer
        return HStack(spacing: 8) {
            Text("App").fontWeight(.medium)
            line(passed: true)
            Text("Stopped at request")
                .fontWeight(.semibold)
                .foregroundStyle(.white)
                .fixedSize()
                .padding(.horizontal, 12)
                .padding(.vertical, 5)
                .background(Capsule().fill(.blue))
            line(passed: false)
            Text(verbatim: answerer.name)
                .fontWeight(.medium)
                .foregroundStyle(answerer.mocked ? Color.orange : .primary)
                .lineLimit(1)
                .frame(maxWidth: 130)
                .fixedSize(horizontal: true, vertical: false)
            line(passed: false)
            Toggle(isOn: stopAtResponse) {
                if stopAtResponse.wrappedValue {
                    Text("Will stop at response")
                } else {
                    Text("Stop at response")
                }
            }
            .toggleStyle(.button)
            .buttonBorderShape(.capsule)
            .fixedSize()
            .disabled(gaveUp || model.request == nil)
            .help("Stop again when the response comes back")
            line(passed: false)
            Text("App").fontWeight(.medium)
        }
        .font(.callout)
    }

    private func line(passed: Bool) -> some View {
        Rectangle()
            .fill(passed ? AnyShapeStyle(.blue) : AnyShapeStyle(.separator))
            .frame(minWidth: 14, maxWidth: .infinity)
            .frame(height: 2)
            .accessibilityHidden(true)
    }

    private var stopAtResponse: Binding<Bool> {
        Binding(
            get: { model.request?.stopAtResponse ?? false },
            set: { model.request?.stopAtResponse = $0 }
        )
    }

    private var gaveUpNote: some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text("The app gave up").font(.headline)
                Text("Raise its timeout: timeoutIntervalForRequest on iOS, readTimeout on OkHttp.")
                    .foregroundStyle(.secondary)
            }
        } icon: {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
        }
    }

    private var footer: some View {
        HStack(spacing: 12) {
            if !gaveUp {
                Button("Abort", role: .destructive) { model.abort() }
                    .help("The app gets a network error")
            }
            if model.response != nil {
                Toggle("Save as mock", isOn: $model.saveAsMock)
            } else if model.held.removable {
                // One of the project is removed in the project.
                Toggle("Remove this breakpoint", isOn: $model.removeBreakpoint)
            }
            Spacer()
            Button {
                if gaveUp {
                    actions.dismiss()
                } else {
                    Task { await model.send() }
                }
            } label: {
                primaryTitle
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(!gaveUp && model.response.map { $0.code == nil } ?? false)
        }
        .padding(EdgeInsets(top: 14, leading: 20, bottom: 16, trailing: 20))
    }

    private var primaryTitle: Text {
        if gaveUp {
            Text("Close")
        } else if let response = model.response {
            Text("Return \(response.status)")
        } else if model.request?.edited == true {
            Text("Continue with edits")
        } else {
            Text("Continue")
        }
    }
}
