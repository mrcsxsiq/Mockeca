import SwiftUI

/// How to connect a device, step by step (screen 23). The proxy takes connections of the
/// network while it is open.
struct ConnectSheet: View {
    let capture: Capture

    @State private var copied = false

    var body: some View {
        @Bindable var model = capture.pairing
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 16) {
                Text("Connect device")
                    .font(.title2.weight(.bold))
                    .accessibilityAddTraits(.isHeader)
                Picker("Kind of device", selection: $model.tab) {
                    ForEach(ConnectTab.allCases) { tab in
                        Text(tab.title).tag(tab)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                content
            }
            .padding(28)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            Divider()
            footer
                .padding(.horizontal, 28)
                .padding(.vertical, 14)
        }
        .frame(width: 680, height: 560)
        .task { await model.opened() }
        .onChange(of: model.tab) { copied = false }
        .onDisappear {
            capture.problem = nil
            capture.notice = nil
            Task { await model.closed() }
        }
    }

    @ViewBuilder private var content: some View {
        let model = capture.pairing
        if model.tab.wireless, model.address == nil {
            Text("This Mac is not on a local network. Join the same Wi-Fi as the phone.")
                .foregroundStyle(.secondary)
        } else {
            HStack(alignment: .top, spacing: 28) {
                VStack(alignment: .leading, spacing: 16) {
                    steps
                    if model.tab.needsTrustConfiguration {
                        trust
                    }
                    if model.tab.wireless {
                        undo
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if model.tab.wireless, let address = model.address {
                    code(for: address)
                } else {
                    prepare.frame(width: 196, alignment: .leading)
                }
            }
        }
    }

    private var steps: some View {
        let model = capture.pairing
        let host = model.address?.host ?? ""
        let port = String(model.address?.port ?? capture.listeningPort ?? Capture.port)
        return ForEach(Array(model.tab.steps(host: host, port: port).enumerated()), id: \.offset) { place, step in
            HStack(alignment: .top, spacing: 12) {
                Text(verbatim: "\(place + 1)")
                    .font(.callout.weight(.bold))
                    .foregroundStyle(.orange)
                    .frame(width: 22, height: 22)
                    .background(.orange.opacity(0.15), in: Circle())
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(step.title).fontWeight(.semibold)
                    Text(step.detail)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                }
            }
            .accessibilityElement(children: .combine)
        }
    }

    /// A phone is set up by hand, and so it has to be undone by hand.
    private var undo: some View {
        Text(capture.pairing.tab == .iPhone
            ? """
            When you are done, set Configure Proxy back to Off, or the iPhone loses its internet when \
            Mockeca closes.
            """
            : """
            When you are done, set the proxy of the Wi-Fi network back to None, or the phone loses its \
            internet when Mockeca closes.
            """)
            .font(.callout)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    private var trust: some View {
        Button("Copy network_security_config", systemImage: copied ? "checkmark" : "doc.on.doc") {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(TrustConfiguration.xml, forType: .string)
            copied = true
        }
        .fixedSize()
        .padding(.leading, 34)
        .help(TrustConfiguration.xml)
    }

    /// What the Mac does by itself for a device that runs on it.
    private var prepare: some View {
        let simulator = capture.pairing.tab == .simulator
        return VStack(alignment: .leading, spacing: 8) {
            Button {
                if simulator {
                    capture.connectSimulators()
                } else {
                    capture.connectEmulators()
                }
            } label: {
                Text(simulator ? "Prepare simulator" : "Prepare emulator")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .disabled(capture.connecting)
            if capture.connecting {
                ProgressView().controlSize(.small)
            } else if !capture.devices.isEmpty {
                Text("Done. Open the app to test.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            if !simulator, let notice = capture.notice {
                Text(verbatim: notice)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
        }
    }

    private func code(for address: NetworkAddress) -> some View {
        let page = "\(address.host):\(address.port)/cert"
        return VStack(spacing: 12) {
            QRCodeView(text: "http://\(page)")
                .frame(width: 190, height: 190)
                .accessibilityLabel("QR code of the certificate page")
            Text(verbatim: page)
                .font(.system(.callout, design: .monospaced))
                .textSelection(.enabled)
        }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            status
            Spacer()
            if !capture.devices.isEmpty {
                Button("Disconnect All") { capture.disconnect() }
            }
            Button("Close") { capture.pairing.showing = false }
                .keyboardShortcut(.cancelAction)
        }
    }

    @ViewBuilder private var status: some View {
        let model = capture.pairing
        if let problem = capture.problem {
            Text(verbatim: problem)
                .foregroundStyle(.red)
                .textSelection(.enabled)
        } else if let device = model.asking.first {
            Text("\(device.name) at \(device.address) wants to use Mockeca")
                .fontWeight(.semibold)
            Button("Don't Allow") { Task { await model.answer(device, allow: false) } }
            Button("Allow") { Task { await model.answer(device, allow: true) } }
                .buttonStyle(.borderedProminent)
        } else if let heard {
            Label("Requests are arriving from \(heard.name)", systemImage: "checkmark.circle.fill")
                .foregroundStyle(.green)
        } else if model.tab.wireless || capture.traffic.requestCount == 0 {
            Circle()
                .strokeBorder(.orange, lineWidth: 2)
                .frame(width: 9, height: 9)
                .accessibilityHidden(true)
            Text("Waiting for the first request from the device").foregroundStyle(.secondary)
        }
    }

    /// An allowed device of the network whose requests are in the table.
    private var heard: DeviceInfo? {
        guard capture.pairing.tab.wireless else { return nil }
        return capture.pairing.allowed.first { device in
            capture.traffic.rows.contains { $0.from == device.address }
        }
    }
}
