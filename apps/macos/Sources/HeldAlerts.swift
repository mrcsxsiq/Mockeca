import Foundation
import UserNotifications

/// Says which requests stopped while Mockeca was not in front, once each, and takes back what
/// was said of those that no longer wait.
@MainActor
final class HeldAlerts {
    private let inFront: () -> Bool
    private let post: (HeldRequest) -> Void
    private let withdraw: ([UInt64]) -> Void
    /// The requests that wait, whether they were said or seen in front.
    private var known: Set<UInt64> = []

    init(
        inFront: @escaping () -> Bool,
        post: @escaping (HeldRequest) -> Void,
        withdraw: @escaping ([UInt64]) -> Void
    ) {
        self.inFront = inFront
        self.post = post
        self.withdraw = withdraw
    }

    func update(_ held: [HeldRequest]) {
        let waiting = held.filter { !$0.gaveUp }
        let ids = Set(waiting.map(\.id))
        let gone = known.subtracting(ids)
        if !gone.isEmpty {
            withdraw(gone.sorted())
        }
        for request in waiting where !known.contains(request.id) && !inFront() {
            post(request)
        }
        known = ids
    }
}

/// The notifications of macOS. It asks to send them when there is the first one to send.
enum HeldNotifications {
    static func post(_ held: HeldRequest) {
        let title = held.atResponse ? String(localized: "Response stopped") : String(localized: "Request stopped")
        // The query may carry secrets, and a notification is kept by the system.
        let body = "\(held.method) \(held.breakpoint.path)"
        let identifier = identifier(held.id)
        Task.detached {
            let center = UNUserNotificationCenter.current()
            guard await (try? center.requestAuthorization(options: [.alert, .sound])) == true else { return }
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            content.sound = .default
            try? await center.add(UNNotificationRequest(identifier: identifier, content: content, trigger: nil))
        }
    }

    static func withdraw(_ ids: [UInt64]) {
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ids.map(identifier))
    }

    private static func identifier(_ id: UInt64) -> String {
        "held-\(id)"
    }
}
