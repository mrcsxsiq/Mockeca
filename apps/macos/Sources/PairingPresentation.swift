import SwiftUI

/// The sheet that connects a device, and the question about a device that tried to use the
/// proxy while the sheet was closed.
struct PairingPresentation: ViewModifier {
    let capture: Capture

    func body(content: Content) -> some View {
        @Bindable var model = capture.pairing
        let waiting = model.showing ? nil : model.asking.first
        content
            .sheet(isPresented: $model.showing) {
                ConnectSheet(capture: capture)
            }
            .alert(
                "Allow this device?",
                isPresented: Binding(get: { waiting != nil }, set: { _ in }),
                presenting: waiting
            ) { device in
                Button("Allow") { Task { await model.answer(device, allow: true) } }
                Button("Don't Allow", role: .cancel) { Task { await model.answer(device, allow: false) } }
            } message: { device in
                Text("""
                \(device.name) at \(device.address) wants to use Mockeca as its proxy. Allow only a device \
                that is yours.
                """)
            }
    }
}
