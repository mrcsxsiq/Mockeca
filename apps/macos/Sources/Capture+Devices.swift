/// The devices that use the proxy, over the engine.
extension Capture {
    var deviceActions: DeviceActions {
        DeviceActions(
            known: pairingActions.devices,
            options: { self.engine?.deviceOptions(key: $0) ?? .initial },
            set: { self.engine?.setDevice(key: $0, options: $1) ?? false },
            rename: { address, name in
                let renamed = await self.onEngine { try $0.renameDevice(address: address, name: name) }
                if renamed {
                    self.traffic.name(address: address, name)
                    await self.pairing.load()
                }
                return renamed
            },
            forget: { address in
                let forgotten = await self.onEngine { try $0.forgetDevice(address: address) }
                if forgotten {
                    await self.pairing.load()
                }
                return forgotten
            },
            allow: { address, allowed in
                let decided = await self.pairingActions.decide(address, allowed)
                if decided {
                    await self.pairing.load()
                }
                return decided
            }
        )
    }

    private func onEngine(_ work: @escaping @Sendable (Engine) throws -> Void) async -> Bool {
        guard let engine else { return false }
        let done: Void? = await perform { try work(engine) }
        return done != nil
    }
}
