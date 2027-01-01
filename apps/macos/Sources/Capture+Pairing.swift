/// The devices of the local network, over the engine.
extension Capture {
    var pairingActions: PairingActions {
        PairingActions(
            connecting: { connecting in
                guard let engine = self.engine else { return nil }
                return await self.perform { try engine.setConnectingDevice(connecting: connecting) } ?? nil
            },
            follow: {
                guard let engine = self.engine else { return nil }
                // Not a failure to tell the user about: the network changed under the app.
                return await Task.detached { try? engine.followNetwork() }.value
            },
            decide: { address, allowed in
                guard let engine = self.engine else { return false }
                let done: Void? = await self.perform {
                    try engine.decideDevice(address: address, allowed: allowed)
                }
                return done != nil
            },
            devices: {
                guard let engine = self.engine else { return [] }
                return await Task.detached { engine.knownDevices() }.value
            }
        )
    }
}
