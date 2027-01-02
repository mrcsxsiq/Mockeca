import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// The Security tab of the Settings window (screen 28).
struct SecuritySettingsView: View {
    @Bindable var model: SecurityModel
    /// Names are kept in a project, so there must be one open to change them.
    let projectOpen: Bool

    @State private var renewing = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            certificate
            hidden
            access
            if let problem = model.problem {
                Text(problem)
                    .font(.callout)
                    .foregroundStyle(.red)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .onAppear { model.reload() }
    }

    private var certificate: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "checkmark.shield")
                .font(.title)
                .foregroundStyle(.tint)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text("Mockeca certificate active")
                    .font(.headline)
                Text(
                    "Created only for this Mac. The private key stays in the Keychain and never goes into the project."
                )
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                HStack {
                    Button("Export certificate") { export() }
                    Button("Generate another") { renewing = true }
                        .disabled(model.renewing)
                }
                .padding(.top, 4)
            }
            Spacer(minLength: 0)
        }
        .padding(12)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
        .confirmationDialog("Generate another certificate?", isPresented: $renewing) {
            Button("Generate another", role: .destructive) {
                Task { await model.renew() }
            }
        } message: {
            Text("Devices are disconnected, and each one that trusts the current certificate has to be set up again.")
        }
    }

    private var hidden: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Hide when saving, copying and exporting")
                    .font(.headline)
                Text("""
                The value becomes “(hidden)” in project files. It stays intact in memory so the request still \
                works.
                """)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            }
            Chips {
                ForEach(model.names, id: \.name) { name in
                    chip(name)
                }
            }
            HStack {
                TextField(text: $model.typed, prompt: Text("header or field")) {
                    Text("Name to hide")
                }
                .labelsHidden()
                .frame(width: 160)
                .onSubmit { model.hide() }
                Button("Hide") { model.hide() }
            }
            .disabled(!projectOpen)
            if !projectOpen {
                Text("Open a project to hide more names: they are kept in it.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func chip(_ name: HiddenName) -> some View {
        HStack(spacing: 6) {
            Text(verbatim: name.name)
                .font(.callout.monospaced())
            if !name.builtIn {
                Button("Stop hiding \(name.name)", systemImage: "xmark") { model.show(name.name) }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .controlSize(.small)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 7))
    }

    private var access: some View {
        Form {
            LabeledContent("Who can use the proxy") {
                VStack(alignment: .leading, spacing: 4) {
                    Toggle("Only devices I approve", isOn: $model.onlyApproved)
                    Text(model.onlyApproved
                        ? "A new device on the network asks for your approval before going through the Mac."
                        : "A new device on the network goes through the Mac without asking.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }

    private func export() {
        guard let pem = model.actions.certificate() else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "Mockeca CA.pem"
        panel.allowedContentTypes = UTType(filenameExtension: "pem").map { [$0] } ?? []
        guard panel.runModal() == .OK, let file = panel.url else { return }
        do {
            try pem.write(to: file, atomically: true, encoding: .utf8)
        } catch {
            NSAlert(error: error).runModal()
        }
    }
}

/// Puts its views one after the other, on as many lines as the width asks for.
private struct Chips: Layout {
    private let spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let places = places(of: subviews, in: proposal.width ?? .infinity)
        let height = places.map(\.maxY).max() ?? 0
        return CGSize(width: proposal.width ?? places.map(\.maxX).max() ?? 0, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        for (view, place) in zip(subviews, places(of: subviews, in: bounds.width)) {
            view.place(
                at: CGPoint(x: bounds.minX + place.minX, y: bounds.minY + place.minY),
                proposal: ProposedViewSize(place.size)
            )
        }
    }

    private func places(of subviews: Subviews, in width: CGFloat) -> [CGRect] {
        var places: [CGRect] = []
        var next = CGPoint.zero
        var lineHeight: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if next.x > 0, next.x + size.width > width {
                next = CGPoint(x: 0, y: next.y + lineHeight + spacing)
                lineHeight = 0
            }
            places.append(CGRect(origin: next, size: size))
            next.x += size.width + spacing
            lineHeight = max(lineHeight, size.height)
        }
        return places
    }
}
