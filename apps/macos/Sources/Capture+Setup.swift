import Network
import UserNotifications

/// The permissions of the first run, asked of macOS and of the engine.
extension Capture {
    var setupActions: SetupActions {
        SetupActions(
            trusted: {
                guard let engine = self.engine else { return false }
                return await Task.detached { engine.certificateTrusted() }.value
            },
            trust: {
                guard let engine = self.engine else { return false }
                // macOS waits for the password: away from the main thread.
                let done: Void? = await self.perform { try engine.trustCertificate() }
                return done != nil
            },
            reachDevices: {
                LocalNetwork.ask()
                // Listening for a moment lets the firewall of the Mac ask, when it is on.
                _ = await self.pairingActions.connecting(true)
                _ = await self.pairingActions.connecting(self.pairing.showing)
            },
            notificationsAllowed: {
                let settings = await UNUserNotificationCenter.current().notificationSettings()
                return settings.authorizationStatus == .authorized
            },
            allowNotifications: {
                let center = UNUserNotificationCenter.current()
                return await (try? center.requestAuthorization(options: [.alert, .sound])) == true
            }
        )
    }
}

/// macOS has no call that asks to use the local network. Looking up a name of it makes it ask;
/// nothing on the network answers to this one.
enum LocalNetwork {
    static func ask() {
        let connection = NWConnection(host: "mockeca-permission.local", port: 9, using: .udp)
        connection.start(queue: .global())
        DispatchQueue.global().asyncAfter(deadline: .now() + 1) { connection.cancel() }
    }
}
