import Foundation

/// What the popup of a held request asks of the engine.
extension Capture {
    func popupActions(for held: HeldRequest) -> PopupActions {
        PopupActions(
            details: { id in
                guard let engine = self.engine else { return nil }
                return await Task.detached { engine.details(id: id) }.value
            },
            next: { id in
                guard let engine = self.engine else { return nil }
                let scenario = self.scenario
                return await Task.detached { engine.nextTime(id: id, scenario: scenario) }.value
            },
            mock: { mock in
                guard let engine = self.engine else { return nil }
                return await Task.detached { engine.mock(mock: mock) }.value
            },
            serverError: { serverErrorResponse() },
            resume: { self.resume(held) },
            change: { changes in
                self.decide(held) { $0.changeRequest(id: held.id, changes: changes) }
            },
            changeResponse: { changes in
                self.decide(held) { $0.changeResponse(id: held.id, changes: changes) }
            },
            answer: { answer in
                self.decide(held) { $0.answerWith(id: held.id, answer: answer) }
            },
            answerNext: { answer in
                _ = self.engine?.answerNext(id: held.id, answer: answer)
            },
            abort: {
                self.decide(held) { $0.abortRequest(id: held.id) }
            },
            saveMock: { name, status, headers, body in
                guard let engine = self.engine, await self.hasProject() else { return }
                await self.perform {
                    _ = try engine.saveMock(id: held.id, name: name, status: status, headers: headers, body: body)
                }
                self.projectWasWritten()
            },
            removeBreakpoint: { self.removeBreakpoint(of: held) },
            resumeOthers: { self.traffic.waiting(besides: held.id).forEach(self.resume) },
            dismiss: { self.dismiss(held) }
        )
    }

    func removeBreakpoint(of held: HeldRequest) {
        setBreakpoint(held.breakpoint.atResponse(held.atResponse), enabled: false)
    }

    /// A request that the engine no longer holds stays on screen: the app gave up, and the
    /// event that says so is on its way.
    private func decide(_ held: HeldRequest, _ send: (Engine) -> Bool) {
        if let engine, send(engine) {
            traffic.release(held.id)
        }
    }
}
