import SwiftUI

/// The three permissions of a new Mac, each done or left for later (screen 31).
struct WelcomeView: View {
    let model: SetupModel
    let createProject: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                Image(nsImage: NSApplication.shared.applicationIconImage)
                    .resizable()
                    .frame(width: 60, height: 60)
                    .accessibilityHidden(true)
                Text(verbatim: "mockeca").font(.system(size: 30, weight: .heavy, design: .rounded))
            }
            Text("Set up this Mac")
                .font(.title.weight(.semibold))
                .padding(.top, 18)
            Text("Three permissions, just once. macOS will ask for your password for the first one.")
                .foregroundStyle(.secondary)
                .padding(.top, 6)
            VStack(alignment: .leading, spacing: 20) {
                ForEach(Array(SetupStep.allCases.enumerated()), id: \.element) { place, step in
                    row(step, number: place + 1)
                }
            }
            .padding(.top, 26)
            Spacer(minLength: 24)
            footer
        }
        .padding(.horizontal, 48)
        .padding(.top, 36)
        .padding(.bottom, 24)
        .frame(width: 640, height: 500)
    }

    private func row(_ step: SetupStep, number: Int) -> some View {
        let done = model.done.contains(step)
        return HStack(alignment: .top, spacing: 14) {
            ZStack {
                Circle().fill(done ? Color.accentColor.opacity(0.18) : Color.secondary.opacity(0.12))
                if done {
                    Image(systemName: "checkmark").foregroundStyle(.tint)
                } else {
                    Text(number, format: .number)
                }
            }
            .fontWeight(.semibold)
            .frame(width: 26, height: 26)
            .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(step.title).fontWeight(.semibold)
                Text(step.explanation).foregroundStyle(.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            if done {
                Text("Done").foregroundStyle(.tint).fontWeight(.medium)
            } else {
                Button(step.action) { Task { await model.run(step) } }
                    .disabled(model.working != nil)
                    .accessibilityLabel(Text(step.title))
            }
        }
    }

    private var footer: some View {
        HStack {
            if model.left == 0 {
                Text("All set on this Mac").foregroundStyle(.secondary)
                Spacer()
                Button("Create Project") {
                    model.close()
                    createProject()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
            } else {
                Text("^[\(model.left) permission](inflect: true) left").foregroundStyle(.secondary)
                Spacer()
                Button("Do It Later") { model.close() }
                    .keyboardShortcut(.cancelAction)
            }
        }
    }
}

extension SetupStep {
    var title: LocalizedStringKey {
        switch self {
        case .certificate: "Install the certificate"
        case .localNetwork: "Accept devices on the local network"
        case .notifications: "Get notifications"
        }
    }

    var explanation: LocalizedStringKey {
        switch self {
        case .certificate:
            "Lets Mockeca read HTTPS on this Mac and in the simulator. The key stays in the Keychain."
        case .localNetwork: "Lets your phone reach Mockeca over Wi-Fi."
        case .notifications:
            "Tells you when a request stops at a breakpoint while you are in another app."
        }
    }

    var action: LocalizedStringKey {
        self == .certificate ? "Install" : "Allow"
    }
}

/// Puts the setup screen over the window when it is due.
struct SetupPresentation: ViewModifier {
    let capture: Capture

    func body(content: Content) -> some View {
        @Bindable var setup = capture.setup
        return content.sheet(isPresented: $setup.showing) {
            WelcomeView(model: setup) { capture.showingProjects = true }
        }
    }
}
