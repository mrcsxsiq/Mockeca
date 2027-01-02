import Foundation

/// What the popup of a held request asks of the engine.
extension Capture {
    /// The tag of a row: sets a breakpoint before the server, or removes those of either side.
    func toggleBreakpoint(_ breakpoint: Breakpoint) {
        let sides = [breakpoint.atResponse(false), breakpoint.atResponse(true)]
        let set = sides.filter(traffic.breakpoints.contains)
        if set.isEmpty {
            setBreakpoint(breakpoint, enabled: true)
        } else {
            set.forEach { setBreakpoint($0, enabled: false) }
        }
    }

    func setBreakpoint(_ breakpoint: Breakpoint, enabled: Bool) {
        engine?.setBreakpoint(
            method: breakpoint.method,
            host: breakpoint.host,
            path: breakpoint.path,
            atResponse: breakpoint.atResponse,
            on: enabled
        )
        traffic.setBreakpoint(breakpoint, enabled: enabled)
    }

    func resume(_ held: HeldRequest) {
        _ = engine?.continueRequest(id: held.id)
        traffic.release(held.id)
    }

    /// Closes the popup of a request the app gave up on.
    func dismiss(_ held: HeldRequest) {
        traffic.release(held.id)
    }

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
