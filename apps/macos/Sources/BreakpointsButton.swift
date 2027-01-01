import SwiftUI

/// How many breakpoints were set in the app, and the list of them.
struct BreakpointsButton: View {
    let capture: Capture

    @State private var showing = false

    var body: some View {
        Button {
            showing.toggle()
        } label: {
            HStack(spacing: 4) {
                Image(systemName: "tag.fill").foregroundStyle(Color.accentColor)
                if !capture.traffic.breakpoints.isEmpty {
                    Text(verbatim: String(capture.traffic.breakpoints.count)).monospacedDigit()
                }
            }
        }
        .accessibilityLabel(Text("Breakpoints, \(capture.traffic.breakpoints.count)"))
        .help("Breakpoints")
        .popover(isPresented: $showing, arrowEdge: .bottom) {
            BreakpointList(capture: capture)
        }
    }
}

private struct BreakpointList: View {
    let capture: Capture

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Breakpoints").font(.headline)
                Spacer()
                Toggle("Enabled", isOn: Binding(
                    get: { capture.breakpointsActive },
                    set: { capture.setBreakpointsActive($0) }
                ))
                .toggleStyle(.checkbox)
            }
            if breakpoints.isEmpty {
                Text("Click the tag beside a request to stop at it.")
                    .foregroundStyle(.secondary)
            } else {
                ForEach(breakpoints, id: \.self, content: row)
            }
            Divider()
            // Comes with the rules screen.
            Button("Conditional breakpoint") {}
                .buttonStyle(.link)
                .disabled(true)
        }
        .padding(16)
        .frame(width: 360)
    }

    private var breakpoints: [Breakpoint] {
        capture.traffic.breakpoints.sorted { ($0.path, $0.method, $0.host) < ($1.path, $1.method, $1.host) }
    }

    private func row(_ breakpoint: Breakpoint) -> some View {
        HStack {
            Image(systemName: "tag.fill").foregroundStyle(Color.accentColor).accessibilityHidden(true)
            Text(verbatim: "\(breakpoint.method) \(breakpoint.path)")
                .lineLimit(1)
                .truncationMode(.middle)
                .help(breakpoint.host + breakpoint.path)
            Spacer()
            Button("Remove breakpoint from \(breakpoint.path)", systemImage: "xmark") {
                capture.setBreakpoint(breakpoint, enabled: false)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.plain)
        }
    }
}
