/// What the user does about a host that is not read.
extension Capture {
    func read(host: String) {
        hosts.record(host, .read)
        traffic.markRead(host: host)
    }

    /// Stops reading a host whose certificate was refused.
    func passThrough(host: String) {
        hosts.record(host, .passThrough)
        traffic.markPassedThrough(host: host)
    }

    /// The button of a row that is a host: reads it, or stops trying to.
    func hostAction(_ row: TrafficRow) {
        if case .refused = row.outcome {
            passThrough(host: row.host)
        } else {
            read(host: row.host)
        }
    }
}
