import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The rules of a project, as the engine would keep them.
@MainActor
private final class FakeRules {
    var rules = [
        RuleDetails(
            id: "rule-1", name: "Catalog down", enabled: true, method: "GET", path: "/v1/products*",
            conditions: [RuleCondition(startsGroup: false, field: .status, name: "", comparison: .is, value: "200")],
            actions: [.setStatus(status: 500), .replaceBody(text: "{}")]
        ),
        RuleDetails(
            id: "rule-2", name: "Maintenance", enabled: false, method: nil, path: "/v1/*",
            conditions: [], actions: [.setStatus(status: 503)]
        ),
    ]
    var written: [String] = []
    var refusal: String?
    /// The requests a rule matches.
    var matching: Set<UInt64> = []

    var actions: RuleActions {
        RuleActions(
            list: { self.rules },
            create: {
                let id = "rule-\(self.rules.count + 1)"
                self.rules.append(RuleDetails(
                    id: id, name: "New rule", enabled: false, method: nil, path: "*",
                    conditions: [], actions: [.setStatus(status: 500)]
                ))
                return id
            },
            change: { rule in
                guard self.refusal == nil else { return self.refusal }
                self.written.append("change \(rule.id)")
                if let index = self.rules.firstIndex(where: { $0.id == rule.id }) {
                    self.rules[index] = rule
                }
                return nil
            },
            move: { id, place in
                self.written.append("move \(id) \(place)")
                guard let from = self.rules.firstIndex(where: { $0.id == id }) else { return }
                let rule = self.rules.remove(at: from)
                self.rules.insert(rule, at: place)
            },
            remove: { id in
                guard self.refusal == nil else { return self.refusal }
                self.written.append("remove \(id)")
                self.rules.removeAll { $0.id == id }
                return nil
            },
            test: { rule, request in
                guard request != 99 else { return nil }
                let mismatch: Mismatch? = self.matching.contains(request) ? nil : .status(status: 404)
                return RuleTrial(
                    mismatch: mismatch, status: 200, body: #"{"a":1}"#, resultStatus: 500,
                    resultBody: #"{"error":true}"#, waitMs: rule.actions.count > 2 ? 8000 : 0,
                    drops: rule.actions.contains(.drop), stops: rule.actions.contains(.breakpoint)
                )
            }
        )
    }
}

@MainActor
struct RulesModelTests {
    private let project = FakeRules()

    private func loaded() async -> RulesModel {
        let model = RulesModel()
        model.actions = project.actions
        await model.load()
        return model
    }

    @Test func whatIsTypedIsWrittenWhenItCanBe() async {
        let model = await loaded()
        #expect(model.selected == "rule-1")
        await model.save()
        #expect(project.written.isEmpty)

        model.draft?.conditions.append(RuleDraft.Condition(field: .requestHeader, comparison: .exists))
        #expect(model.draft?.problem == .name)
        await model.save()
        #expect(project.written.isEmpty)

        model.draft?.conditions[1].name = " X-App-Version "
        await model.save()
        #expect(project.written == ["change rule-1"])
        #expect(project.rules[0].conditions[1].name == "X-App-Version")
        // An operator without a value writes none.
        #expect(project.rules[0].conditions[1].value.isEmpty)

        // Reading the project again leaves what is on screen as it is.
        let line = model.draft?.conditions[1].id
        await model.load()
        #expect(model.draft?.conditions[1].id == line)

        // Selecting another rule writes first.
        model.draft?.name = "Catalog is down"
        await model.select("rule-2")
        #expect(project.rules[0].name == "Catalog is down")
        #expect(model.draft?.name == "Maintenance")
    }

    @Test func aRefusedChangeIsSaidAndTriedAgain() async {
        let model = await loaded()
        project.refusal = "the rule has a regular expression that cannot be read"

        model.draft?.conditions[0].comparison = .matches
        await model.save()
        #expect(model.refusal == project.refusal)
        #expect(project.written.isEmpty)

        project.refusal = nil
        await model.save()
        #expect(model.refusal == nil)
        #expect(project.written == ["change rule-1"])
    }

    @Test func aRuleIsAddedTurnedOnMovedAndRemoved() async {
        let model = await loaded()

        await model.add()
        #expect(model.selected == "rule-3")

        // Turning one on keeps what is typed in it and not written yet.
        model.draft?.name = "Slow"
        await model.toggle("rule-3")
        #expect(project.rules[2].enabled)
        #expect(project.rules[2].name == "New rule")
        #expect(model.draft?.name == "Slow")
        #expect(model.draft?.enabled == true)

        await model.move(from: IndexSet(integer: 2), to: 0)
        #expect(model.rules.map(\.id) == ["rule-3", "rule-1", "rule-2"])
        #expect(model.rules[0].name == "Slow")
        await model.move("rule-3", by: 1)
        #expect(model.rules.map(\.id) == ["rule-1", "rule-3", "rule-2"])
        await model.move("rule-2", by: 1)
        #expect(model.rules.map(\.id) == ["rule-1", "rule-3", "rule-2"])

        await model.remove("rule-3")
        #expect(model.selected == "rule-2")

        project.refusal = "the scenario `Offline` uses this rule"
        await model.remove("rule-2")
        #expect(model.removalRefused == project.refusal)
        model.removalRefused = nil
        await model.toggle("rule-1")
        #expect(model.removalRefused == project.refusal)

        project.refusal = nil
        await model.remove("rule-2")
        await model.remove("rule-1")
        #expect(model.selected == nil)
        #expect(model.draft == nil)
        await model.tryOut()
        #expect(model.trial == nil)
    }

    @Test func theTesterTakesTheNewestRequestThatMatchesUnlessOneIsPicked() async {
        let model = await loaded()
        model.samples = [3, 99, 2, 1].map { RuleSample(id: $0, title: "GET /\($0)") }

        await model.tryOut()
        #expect(model.tried == 3)
        #expect(model.trial?.mismatch == .status(status: 404))

        project.matching = [2]
        await model.tryOut()
        #expect(model.tried == 2)

        await model.pick(1)
        #expect(model.tried == 1)
        // One that is not remembered any more gives way.
        await model.pick(99)
        #expect(model.tried == 2)
    }

    @Test func aRuleMadeOutOfARequestIsShownWithIt() async {
        let model = await loaded()
        model.samples = [RuleSample(id: 7, title: "GET /7")]
        model.reveal = RuleReveal(id: "rule-2", request: 7)

        await model.load()
        await model.tryOut()

        #expect(model.selected == "rule-2")
        #expect(model.tried == 7)
        #expect(model.reveal == nil)
    }

    @Test func aLineKeepsWhatItDoesNotUse() {
        var draft = RuleDraft(project.rules[0])
        #expect(draft.details == project.rules[0])

        draft.actions[1].kind = .wait
        draft.actions[1].kind = .replaceBody
        #expect(draft.details == project.rules[0])

        let others: [RuleAction] = [.changeField(path: "a", value: "1"), .wait(seconds: 3), .drop, .breakpoint]
        #expect(others.map { RuleDraft.Action($0).action } == others)

        draft.path = "  "
        #expect(draft.problem == .path)
        draft.path = "/a"
        draft.actions[0].status = 42
        #expect(draft.problem == .status)
    }

    @Test func aRuleReadsAsASentence() {
        var rule = project.rules[0]
        #expect(rule.scope == "GET /v1/products*")
        #expect(rule.sentence == "If status 200, returns 500, replaces the body")
        #expect(project.rules[1].scope == "Any method /v1/*")
        #expect(project.rules[1].sentence == "Always returns 503")

        rule.conditions = [
            RuleCondition(
                startsGroup: false,
                field: .requestHeader,
                name: "X-App-Version",
                comparison: .is,
                value: "3.1.0"
            ),
            RuleCondition(startsGroup: true, field: .cookie, name: "id", comparison: .notExists, value: ""),
            RuleCondition(startsGroup: false, field: .call, name: "", comparison: .greaterThan, value: "2"),
        ]
        rule.actions = [.changeField(path: "a.b", value: "1"), .wait(seconds: 8), .drop, .breakpoint]
        #expect(rule.sentence == "If X-App-Version is 3.1.0 or id does not exist and call greater than 2, "
            + "changes a.b, waits 8 s, drops the connection, stops at the breakpoint")
    }

    @Test func theTesterOffersTheAnsweredRequests() {
        let traffic = TrafficModel()
        traffic.apply((1 ... 3).map { id in
            .request(
                id: UInt64(id), method: "GET", scheme: "https", host: "api.example.com", port: nil,
                target: "/v1/orders/\(id)", via: 9090, from: nil, at: .now
            )
        })
        traffic.apply([.response(id: 1, status: 200), .response(id: 2, status: 404)])

        let samples = RuleSample.latest(of: traffic.rows)

        #expect(samples.map(\.id) == [2, 1])
        #expect(samples.first?.title == "GET /v1/orders/2 · 404")
    }

    @Test func theScreenIsDrawn() async throws {
        let model = await loaded()
        model.samples = [RuleSample(id: 1, title: "GET /v1/products · 200")]
        project.matching = [1]
        model.draft?.conditions += [
            RuleDraft.Condition(startsGroup: true, field: .query, name: "page", comparison: .exists, value: ""),
        ]
        model.draft?.actions += [
            RuleDraft.Action(kind: .changeField), RuleDraft.Action(kind: .wait), RuleDraft.Action(kind: .drop),
        ]
        await model.tryOut()
        try await draw(screen(model))
        model.draft?.actions.append(RuleDraft.Action(kind: .breakpoint))
        model.draft?.path = ""
        await model.tryOut()
        try await draw(screen(model))
        #expect(model.trial?.stops == true)

        let empty = RulesModel()
        try await draw(screen(empty))
        try await draw(RulesView(
            model: empty, hasProject: false, reload: "", samples: [], openProjects: {}
        ))
    }

    private func screen(_ model: RulesModel) -> some View {
        RulesView(model: model, hasProject: true, reload: "", samples: model.samples, openProjects: {})
    }

    private func draw(_ view: some View) async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1230, height: 740),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view.frame(width: 1230, height: 740))
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        try await Task.sleep(for: .milliseconds(200))
    }

    @Test func withNoEngineNothingIsWritten() async {
        let actions = Capture().ruleActions
        let rule = project.rules[0]

        #expect(await actions.list().isEmpty)
        #expect(await actions.create() == nil)
        #expect(await actions.change(rule) == "The proxy is not running.")
        #expect(await actions.remove(rule.id) == "The proxy is not running.")
        await actions.move(rule.id, 0)
        #expect(await actions.test(rule, 1) == nil)
    }
}
