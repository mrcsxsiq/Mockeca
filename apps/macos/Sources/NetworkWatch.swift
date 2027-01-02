import Network

/// Says when the Mac moves to another network, so that the proxy follows.
@MainActor
final class NetworkWatch {
    private let monitor = NWPathMonitor()

    init(changed: @escaping @MainActor () async -> Void) {
        monitor.pathUpdateHandler = { _ in
            Task { @MainActor in await changed() }
        }
        monitor.start(queue: .global(qos: .utility))
    }

    deinit {
        monitor.cancel()
    }
}
