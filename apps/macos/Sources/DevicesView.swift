import SwiftUI

/// Each device with its own scenario and network, and whether HTTPS can be read (screen 22).
struct DevicesView: View {
    @Bindable var model: DevicesModel
    let scenarios: [String]
    /// The port the proxy listens on.
    let port: UInt16?
    let paused: Bool
    let connect: () -> Void
    let viewTraffic: (Device) -> Void

    var body: some View {
        if model.devices.isEmpty {
            ContentUnavailableView {
                Label("No device yet", systemImage: "iphone")
            } description: {
                Text("A device shows here once it is connected or sends a request.")
            } actions: {
                Button("Connect Device…", action: connect)
                    .buttonStyle(.borderedProminent)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            HStack(spacing: 0) {
                DeviceTable(model: model, scenarios: scenarios, paused: paused)
                    .frame(maxWidth: .infinity)
                if let device = model.current {
                    Divider()
                    DeviceDetail(model: model, device: device, port: port, viewTraffic: viewTraffic)
                        .id(device.key)
                        .frame(width: 340)
                }
            }
        }
    }
}

private struct DeviceTable: View {
    @Bindable var model: DevicesModel
    let scenarios: [String]
    let paused: Bool

    var body: some View {
        Table(model.devices, selection: Binding(get: { model.current?.key }, set: { model.selected = $0 })) {
            TableColumn("Device") { device in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: device.name).fontWeight(.semibold)
                    Text(verbatim: device.subtitle).font(.caption).foregroundStyle(.secondary)
                }
                .padding(.vertical, 4)
            }
            .width(min: 140, ideal: 200)
            TableColumn("HTTPS") { device in
                let status = status(of: device)
                Text(status.title).foregroundStyle(status.color)
            }
            .width(min: 90, ideal: 110)
            TableColumn("Scenario") { device in
                Picker("Scenario", selection: choice(of: device, \.scenario)) {
                    Text("Follows the project").tag(String?.none)
                    ForEach(scenarios, id: \.self) { name in
                        Text(verbatim: name).tag(String?.some(name))
                    }
                }
                .labelsHidden()
                .disabled(!device.allowed)
            }
            .width(min: 130, ideal: 180)
            TableColumn("Network") { device in
                Picker("Network", selection: choice(of: device, \.network)) {
                    ForEach(DeviceNetwork.all, id: \.self) { network in
                        Text(verbatim: network.title).tag(network)
                    }
                }
                .labelsHidden()
                .disabled(!device.allowed)
            }
            .width(min: 100, ideal: 130)
            TableColumn("Requests") { device in
                Text(model.seen[device.key]?.requests ?? 0, format: .number)
                    .monospacedDigit()
            }
            .width(min: 60, ideal: 70)
        }
    }

    private func status(of device: Device) -> (title: LocalizedStringKey, color: Color) {
        let seen = model.seen[device.key]
        if !device.allowed {
            return ("Not allowed", .red)
        }
        if paused || !model.options(of: device.key).captured {
            return ("Capture paused", .secondary)
        }
        if seen?.rejected == true {
            return ("Not trusted", .red)
        }
        return seen?.readHTTPS == true ? ("Reading", .primary) : ("No request yet", .secondary)
    }

    private func choice<Value>(
        of device: Device,
        _ option: WritableKeyPath<DeviceOptions, Value>
    ) -> Binding<Value> {
        Binding(
            get: { model.options(of: device.key)[keyPath: option] },
            set: { value in model.set(device.key) { $0[keyPath: option] = value } }
        )
    }
}

/// The connection of one device, step by step, and what is captured of it.
struct DeviceDetail: View {
    let model: DevicesModel
    let device: Device
    let port: UInt16?
    let viewTraffic: (Device) -> Void

    @State private var renaming = false
    @State private var name = ""

    private var seen: DeviceSeen {
        model.seen[device.key] ?? DeviceSeen()
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                connection
                if seen.rejected {
                    TrustHelp(kind: device.kind) { model.testAgain(device.key) }
                }
                if device.allowed {
                    capture
                }
                actions
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .alert("Rename Device", isPresented: $renaming) {
            TextField("Name", text: $name)
            Button("Rename") {
                if let address = device.address {
                    Task { await model.rename(address, to: name) }
                }
            }
            Button("Cancel", role: .cancel) {}
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: device.name).font(.headline)
            Text(verbatim: device.address ?? device.subtitle).foregroundStyle(.secondary)
        }
        .textSelection(.enabled)
    }

    private var connection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Connection").font(.subheadline).foregroundStyle(.secondary)
            if device.address == nil {
                check(true, "Runs on this Mac")
            } else if device.allowed {
                check(true, "Reaches the Mac over the network")
            } else {
                check(false, "Not allowed to use the proxy")
            }
            if seen.requests > 0 || seen.rejected, let port {
                check(true, "Using the proxy on port \(String(port))")
            } else {
                check(nil, "No request through the proxy yet")
            }
            if seen.rejected {
                check(false, "The app does not accept the certificate")
            } else if seen.readHTTPS {
                check(true, "Certificate trusted")
            } else {
                check(nil, "No HTTPS request read yet")
            }
            if let last = seen.last {
                check(true, "Last request: \(last.formatted(date: .omitted, time: .standard))")
            }
        }
    }

    private var capture: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Capture").font(.subheadline).foregroundStyle(.secondary)
            Toggle("Capture from this device", isOn: option(\.captured))
            Toggle("Only project hosts", isOn: option(\.onlyListedHosts))
                .help("Hosts that the project does not list pass through without showing")
        }
    }

    private var actions: some View {
        HStack {
            if device.allowed {
                Button("View in Traffic") { viewTraffic(device) }
            }
            if let address = device.address {
                if device.allowed {
                    Button("Rename…") {
                        name = device.name
                        renaming = true
                    }
                } else {
                    Button("Allow") { Task { await model.allow(address) } }
                }
                Button("Forget", role: .destructive) { Task { await model.forget(address) } }
                    .help("The device is asked about again the next time it tries")
            }
        }
    }

    /// `passed` is none for what has not happened yet.
    private func check(_ passed: Bool?, _ text: LocalizedStringKey) -> some View {
        let symbol = switch passed {
        case true?: "checkmark"
        case false?: "xmark"
        case nil: "circle.dotted"
        }
        return Label {
            Text(text)
        } icon: {
            Image(systemName: symbol)
                .foregroundStyle(passed == false ? Color.red : passed == true ? .accentColor : .secondary)
        }
        .accessibilityValue(passed == false ? Text("Problem") : Text(verbatim: ""))
    }

    private func option(_ option: WritableKeyPath<DeviceOptions, Bool>) -> Binding<Bool> {
        Binding(
            get: { model.options(of: device.key)[keyPath: option] },
            set: { value in model.set(device.key) { $0[keyPath: option] = value } }
        )
    }
}

/// What to do when an app does not accept the certificate.
private struct TrustHelp: View {
    let kind: DeviceKind
    let testAgain: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("The app does not trust the certificate").fontWeight(.semibold)
            switch kind {
            case .android:
                Text("""
                On Android, an app accepts user certificates only when its debug build allows it. Put this in \
                network_security_config:
                """)
                Text(verbatim: TrustConfiguration.xml)
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color(nsColor: .textBackgroundColor), in: .rect(cornerRadius: 6))
                TrustConfigurationButton()
            case .iPhone:
                Text("On the device, turn on full trust in Settings, General, About, Certificate Trust Settings.")
            case .thisMac, .other:
                Text("Install the certificate where the app runs and trust it there.")
            }
            Text("An app that pins its certificate still refuses it.")
                .foregroundStyle(.secondary)
            Button("Test Again", action: testAgain)
                .help("The next request says whether the certificate is accepted")
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.orange.opacity(0.12), in: .rect(cornerRadius: 8))
    }
}
