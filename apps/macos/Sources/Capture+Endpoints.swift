/// The saved endpoints, read and written through the engine.
extension Capture {
    var endpointActions: EndpointActions {
        EndpointActions(
            list: {
                guard let engine = self.engine else { return [] }
                return await Task.detached { engine.endpoints() }.value
            },
            mock: { mock in
                guard let engine = self.engine else { return nil }
                return await Task.detached { engine.mock(mock: mock) }.value
            },
            change: { endpoint, request in
                await self.edit { try $0.changeEndpoint(id: endpoint, request: request) }
            },
            answer: { endpoint, answer in
                await self.edit { try $0.answerEndpoint(id: endpoint, answer: answer) }
            },
            remove: { endpoint in
                await self.edit { try $0.removeEndpoint(id: endpoint) }
            },
            newMock: { endpoint, name in
                await self.edit { try $0.newMock(endpoint: endpoint, name: name) }
            },
            changeMock: { endpoint, mock in
                await self.edit { try $0.changeMock(endpoint: endpoint, changed: mock) }
            },
            removeMock: { mock in
                await self.edit { try $0.removeMock(mock: mock) }
            }
        )
    }

    /// Writes to the open project, and tells the screens that it changed.
    @discardableResult
    private func edit<T: Sendable>(_ work: @escaping @Sendable (Engine) throws -> T) async -> T? {
        guard let engine else { return nil }
        let done = await perform { try work(engine) }
        projectWasWritten()
        return done
    }
}
