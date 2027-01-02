/// What the live messages screen asks of the engine. Each call only leaves a note for the
/// connection, so none of them waits.
extension Capture {
    var liveActions: LiveActions {
        LiveActions(
            text: { [engine] id, seq in engine?.messageText(id: id, seq: seq) },
            hold: { [engine] hold in engine?.setHoldMessages(hold: hold) },
            send: { [engine] id, toApp, text in
                engine?.sendMessage(id: id, toApp: toApp, text: text) ?? false
            },
            release: { [engine] id, seq, text in
                engine?.releaseMessage(id: id, seq: seq, text: text) ?? false
            },
            discard: { [engine] id, seq in engine?.discardMessage(id: id, seq: seq) ?? false },
            drop: { [engine] id in engine?.dropConnection(id: id) ?? false }
        )
    }
}
