import SwiftUI

/// The popup of a request stopped before it goes to the server.
struct HeldRequestView: View {
    let capture: Capture
    let held: HeldRequest
    /// How many other requests wait behind this one.
    let waiting: Int

    @State private var json = "{\n  \n}"
    @State private var status = 200
    @State private var removeBreakpoint = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            if held.gaveUp {
                gaveUp
            } else if held.atResponse {
                Text("Replace the answer").font(.headline)
            } else {
                Text("Answer without calling the server").font(.headline)
            }
            JSONEditor(text: $json)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(.separator))
            HStack {
                if isValidJSON {
                    Text("Valid JSON").foregroundStyle(.secondary)
                } else {
                    Text("Not valid JSON").foregroundStyle(.red)
                }
                Spacer()
                TextField("Status", value: $status, format: .number.grouping(.never))
                    .frame(width: 130)
            }
            footer
        }
        .padding(20)
        .frame(width: 740, height: 580)
        // Only a decision closes it: a request must not stay held with nothing on screen.
        .interactiveDismissDisabled()
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline) {
            Image(systemName: "tag.fill").foregroundStyle(.blue).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: "\(held.method) \(held.path)")
                    .font(.title3.weight(.semibold))
                    .lineLimit(2)
                    .truncationMode(.middle)
                if held.atResponse {
                    Text("\(held.host), before the app gets the answer").foregroundStyle(.secondary)
                } else {
                    Text("\(held.host), before it goes to the server").foregroundStyle(.secondary)
                }
            }
            Spacer()
            VStack(alignment: .trailing, spacing: 2) {
                Text(held.since, style: .relative).monospacedDigit().foregroundStyle(.blue)
                if waiting > 0 {
                    Text("^[\(waiting) more request](inflect: true) waiting").foregroundStyle(.secondary)
                }
            }
        }
    }

    private var gaveUp: some View {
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
        HStack {
            // One of the project is removed in the project.
            if held.removable {
                Toggle("Remove this breakpoint", isOn: $removeBreakpoint)
            }
            Spacer()
            if held.gaveUp {
                Button("Close") { finish { capture.dismiss(held) } }
                    .keyboardShortcut(.cancelAction)
            } else {
                Button("Answer with this JSON") {
                    finish { capture.answer(held, status: UInt16(clamping: status), json: json) }
                }
                .keyboardShortcut(.return)
                .disabled(!(100 ... 599).contains(status))
                Button("Continue") { finish { capture.resume(held) } }
                    .buttonStyle(.borderedProminent)
            }
        }
    }

    private var isValidJSON: Bool {
        (try? JSONSerialization.jsonObject(with: Data(json.utf8), options: .fragmentsAllowed)) != nil
    }

    private func finish(_ action: () -> Void) {
        if removeBreakpoint {
            let path = String(held.path.prefix { $0 != "?" })
            capture.setBreakpoint(Breakpoint(method: held.method, host: held.host, path: path), enabled: false)
        }
        action()
    }
}
