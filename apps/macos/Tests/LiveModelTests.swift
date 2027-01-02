import Foundation
@testable import Mockeca
import Testing

/// Stands for the engine: says what was asked of it.
@MainActor
final class FakeLive {
    var texts: [UInt64: String] = [:]
    var holding = false
    var sent: [String] = []
    var released: [String] = []
    var discarded: [UInt64] = []
    var dropped: [UInt64] = []

    var actions: LiveActions {
        LiveActions(
            text: { _, seq in self.texts[seq] },
            hold: { self.holding = $0 },
            send: { _, toApp, text in
                self.sent.append("\(toApp ? "app" : "server"): \(text)")
                return true
            },
            release: { _, seq, text in
                self.released.append("\(seq) \(text ?? "as it is")")
                return true
            },
            discard: { _, seq in
                self.discarded.append(seq)
                return true
            },
            drop: { id in
                self.dropped.append(id)
                return true
            }
        )
    }
}

@MainActor
struct LiveModelTests {
    let engine = FakeLive()

    func model(serverEvents: Bool = false) -> LiveModel {
        let model = LiveModel()
        model.actions = engine.actions
        model.apply([.opened(
            id: 1,
            kind: serverEvents ? .serverEvents : .webSocket,
            host: "api.example.com",
            target: "/live?token=abc"
        )])
        return model
    }

    func message(_ seq: UInt64, _ text: String, held: Bool = false, simulated: Bool = false) -> TrafficEvent {
        engine.texts[seq] = text
        return .message(
            id: 1, seq: seq, toApp: true, at: Date(timeIntervalSince1970: 0), size: UInt64(text.utf8.count),
            text: true, preview: text, held: held, simulated: simulated
        )
    }

    @Test func aConnectionIsListedWithoutItsQueryAndShowsItsLatestMessage() {
        let model = model()

        model.apply([message(1, "one"), message(2, "two")])

        #expect(model.current?.path == "/live")
        #expect(model.current?.messages.map(\.id) == [1, 2])
        #expect(model.shown?.id == 2)
        #expect(model.text == "two")
    }

    @Test func turnedOffNothingIsListedOrHeld() {
        let model = model()
        model.holding = true

        model.enabled = false
        model.apply([.opened(id: 2, kind: .webSocket, host: "api.example.com", target: "/other")])

        #expect(model.connections.isEmpty)
        #expect(model.selected == nil)
        #expect(!model.holding)
        #expect(engine.holding == false)
    }

    @Test func aHeldMessageStaysInFrontAndIsReleasedAsItIsOrAsEdited() {
        let model = model()
        model.holding = true
        model.apply([message(1, "one", held: true), message(2, "two", held: true)])

        #expect(engine.holding)
        #expect(model.shown?.id == 1)
        model.release()
        model.apply([.released(id: 1, seq: 1, size: 3, preview: "one")])

        #expect(model.shown?.id == 2)
        model.text = "edited"
        // Another message arriving does not take away what is being edited.
        model.apply([message(3, "three", held: true)])
        model.release()

        #expect(model.text == "edited")
        #expect(engine.released == ["1 as it is", "2 edited"])
    }

    @Test func aHeldJsonIsEditedIndentedAndGoesOnCompact() {
        let model = model()
        model.apply([message(1, #"{"a":1}"#, held: true), message(2, #"{"b":2}"#, held: true)])

        #expect(model.text.contains("\n"))
        model.release()
        model.apply([.released(id: 1, seq: 1, size: 7, preview: #"{"a":1}"#)])
        model.text = model.text.replacingOccurrences(of: "2", with: "3")
        model.release()

        #expect(engine.released == ["1 as it is", #"2 {"b":3}"#])
    }

    @Test func aDiscardedMessageLeavesTheList() {
        let model = model()
        model.apply([message(1, "one", held: true)])

        model.discard()
        model.apply([.discarded(id: 1, seq: 1)])

        #expect(engine.discarded == [1])
        #expect(model.current?.messages.isEmpty == true)
        #expect(model.text.isEmpty)
    }

    @Test func aStreamOfEventsShowsTheDataAndOnlySendsToTheApp() {
        let model = model(serverEvents: true)
        model.apply([message(1, "data: {\ndata: }")])

        #expect(model.text == "{\n}")
        model.compose()
        model.draft?.text = "{}"
        model.draft?.toApp = false
        model.send()

        #expect(engine.sent == ["app: {}"])
        #expect(model.draft == nil)
    }

    @Test func onlyDataIsTakenOutOfItsFields() {
        #expect(LiveModel.data(ofEvent: "data:1") == "1")
        #expect(LiveModel.data(ofEvent: "event: a\ndata: 1") == "event: a\ndata: 1")
        #expect(LiveModel.data(ofEvent: "").isEmpty)
    }

    @Test func aMessageIsResentAndACopyOfItCanBeEdited() {
        let model = model()
        model.apply([message(1, "one")])

        model.resend()
        model.editCopy()
        model.draft?.text = "one more"
        model.draft?.toApp = false
        model.send()

        #expect(engine.sent == ["app: one", "server: one more"])
    }

    @Test func aMessageRepeatsUntilItIsStoppedOrTheConnectionCloses() async throws {
        let model = model()
        model.pause = { _ in try await Task.sleep(for: .milliseconds(5)) }
        model.compose()
        model.draft?.text = "ping"
        model.draft?.every = .everySecond

        model.send()
        for _ in 0 ..< 200 where engine.sent.count < 3 {
            try await Task.sleep(for: .milliseconds(10))
        }

        #expect(engine.sent.count >= 3)
        #expect(model.repeating == 1)
        model.apply([.closed(id: 1)])

        #expect(model.repeating == nil)
        #expect(model.current?.open == false)
    }

    @Test func clearingKeepsWhatIsOpenAndForgetsWhatIsOver() {
        let model = model()
        model.apply([
            message(1, "one"),
            .opened(id: 2, kind: .webSocket, host: "api.example.com", target: "/old"),
            .closed(id: 2),
        ])

        model.cleared()

        #expect(model.connections.map(\.id) == [1])
        #expect(model.current?.messages.isEmpty == true)
    }

    @Test func droppingAsksTheEngine() {
        let model = model()

        model.drop()

        #expect(engine.dropped == [1])
    }
}
