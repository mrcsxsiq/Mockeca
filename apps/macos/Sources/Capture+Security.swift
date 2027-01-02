/// What the Security tab asks of the engine.
extension Capture {
    var securityActions: SecurityActions {
        SecurityActions(
            names: { self.engine?.hiddenNames() ?? [] },
            setHidden: { name, hidden in
                do {
                    try self.engine?.setNameHidden(name: name, hidden: hidden)
                    self.projectWasWritten()
                    return nil
                } catch {
                    return self.message(of: error)
                }
            },
            onlyApproved: { self.engine?.setOnlyApproved(onlyApproved: $0) },
            certificate: { self.engine?.certificatePem() },
            renew: { await self.renewCertificate() }
        )
    }

    private func renewCertificate() async -> String? {
        // Devices that are connected trust the certificate that goes away.
        await disconnectDevices()
        guard let engine else { return nil }
        do {
            // Away from the main thread: macOS may ask before it writes to the Keychain.
            try await Task.detached { try engine.newCertificate() }.value
            return nil
        } catch {
            return message(of: error)
        }
    }
}
