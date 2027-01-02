import SwiftUI

/// Why a host's certificate was refused and what can be done about it (SPEC section 13), where
/// the details of a request would be.
struct RefusedHostView: View {
    let row: TrafficRow
    /// The device accepted the certificate for other requests, so it is the app that pins.
    let trusted: Bool
    let passThrough: () -> Void
    let close: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                header
                Text(why)
                VStack(alignment: .leading, spacing: 6) {
                    Button("Pass This Host Through", action: passThrough)
                        .buttonStyle(.borderedProminent)
                    Text("It is then not read, until you ask to read it again or quit Mockeca.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Divider()
                Text("An Android app also has to allow user certificates in its debug build.")
                TrustConfigurationButton()
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(12)
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text("HTTPS rejected at \(row.host)")
                    .font(.headline)
                    .accessibilityAddTraits(.isHeader)
                Text(verbatim: [row.deviceText, row.timeText].compactMap(\.self).joined(separator: ", "))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            Button("Close Inspector", systemImage: "xmark", action: close)
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
        }
    }

    private var why: LocalizedStringKey {
        trusted
            ? """
            The app only accepts the original certificate from this server (certificate pinning). \
            Mockeca cannot read it and does not try to.
            """
            : """
            The app did not accept the Mockeca certificate. Either the device does not trust it yet, \
            or the app only accepts the original certificate from this server (certificate pinning).
            """
    }
}
