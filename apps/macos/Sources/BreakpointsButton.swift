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
                    Text(verbatim: String(capture.traffic.breakpoints.places.count)).monospacedDigit()
                }
            }
        }
        .accessibilityLabel(Text("Breakpoints, \(capture.traffic.breakpoints.places.count)"))
        .help("Breakpoints")
        .popover(isPresented: $showing, arrowEdge: .bottom) {
            BreakpointList(capture: capture)
        }
    }
}

struct BreakpointList: View {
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
            if capture.traffic.breakpoints.isEmpty {
                Text("Click the tag beside a request to stop at it.")
                    .foregroundStyle(.secondary)
            } else {
                ForEach(capture.traffic.breakpoints.places, id: \.self, content: row)
            }
            Divider()
            // Comes with the rules screen.
            Button("Conditional breakpoint") {}
                .buttonStyle(.link)
                .disabled(true)
        }
        .padding(16)
        .frame(width: 390)
    }

    private func row(_ place: Breakpoint) -> some View {
        HStack(spacing: 8) {
            Image(nsImage: BreakpointMark.image(capture.traffic.breakpoints.sides(of: place)))
                .foregroundStyle(Color.accentColor)
                .accessibilityHidden(true)
            Text(verbatim: "\(place.method) \(place.path)")
                .lineLimit(1)
                .truncationMode(.middle)
                .help(place.host + place.path)
            Spacer()
            Toggle("Request", isOn: side(of: place, atResponse: false))
                .accessibilityLabel("Stop at request of \(place.path)")
            Toggle("Response", isOn: side(of: place, atResponse: true))
                .accessibilityLabel("Stop at response of \(place.path)")
            Button("Remove breakpoint from \(place.path)", systemImage: "xmark") {
                // Removes both sides.
                capture.toggleBreakpoint(place)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.plain)
        }
        .toggleStyle(.button)
        .controlSize(.small)
    }

    private func side(of place: Breakpoint, atResponse: Bool) -> Binding<Bool> {
        let breakpoint = place.atResponse(atResponse)
        return Binding(
            get: { capture.traffic.breakpoints.contains(breakpoint) },
            set: { capture.setBreakpoint(breakpoint, enabled: $0) }
        )
    }
}
