import AppKit
import SwiftUI

/// Copies what an Android app needs to trust the certificate in its debug build.
struct TrustConfigurationButton: View {
    @State private var copied = false

    var body: some View {
        Button("Copy network_security_config", systemImage: copied ? "checkmark" : "doc.on.doc") {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(TrustConfiguration.xml, forType: .string)
            copied = true
        }
        .fixedSize()
        .help(TrustConfiguration.xml)
    }
}
