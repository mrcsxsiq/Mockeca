import AppKit
import UniformTypeIdentifiers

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
            changeMock: { endpoint, mock in
                await self.edit { try $0.changeMock(endpoint: endpoint, changed: mock) }
            },
            removeMock: { mock in
                await self.edit { try $0.removeMock(mock: mock) }
            },
            sequence: { endpoint, steps, restarts in
                await self.edit { try $0.setSequence(id: endpoint, steps: steps, restarts: restarts) }
            },
            random: { endpoint, shares in
                await self.edit { try $0.setRandom(id: endpoint, shares: shares) }
            },
            restart: { endpoint in
                self.engine?.restartSequence(id: endpoint)
            },
            content: { mock, content in
                await self.edit { try $0.setContent(mock: mock, content: content) }
            },
            chooseFile: { Self.chooseFile() },
            fileSize: { file in
                guard let folder = self.projectFolder else { return nil }
                let values = try? folder.appending(path: file).resourceValues(forKeys: [.fileSizeKey])
                return values?.fileSize
            },
            recordings: { endpoint in
                guard let engine = self.engine else { return [] }
                return await Task.detached { engine.recordings(endpoint: endpoint) }.value
            },
            recording: { recording in
                guard let engine = self.engine else { return nil }
                return await Task.detached { engine.recording(recording: recording) }.value
            },
            removeRecording: { recording in
                await self.edit { try $0.removeRecording(recording: recording) }
            },
            mockRecording: { recording, name in
                await self.edit { try $0.mockRecording(recording: recording, name: name) }
            },
            createEndpoint: { method, path, response in
                await self.create { try $0.createEndpoint(method: method, path: path, response: response) }
            },
            createResponse: { endpoint, response, answers in
                await self.create {
                    try $0.createResponse(endpoint: endpoint, response: response, answers: answers)
                }
            }
        )
    }

    /// What goes wrong is said in the sheet, which an alert of the window would not reach.
    private func create(
        _ work: @escaping @Sendable (Engine) throws -> MockRef
    ) async -> Result<MockRef, EditProblem> {
        guard let engine else {
            return .failure(EditProblem(message: String(localized: "The proxy is not running.")))
        }
        do {
            let made = try await Task.detached { try work(engine) }.value
            projectWasWritten()
            return .success(made)
        } catch {
            return .failure(EditProblem(message: message(of: error)))
        }
    }

    /// The type of the file goes in the `Content-Type` of the response.
    static func contentType(of file: URL) -> String {
        UTType(filenameExtension: file.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
    }

    private static func chooseFile() -> NewContent? {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = false
        panel.message = String(localized: "Choose the file this response sends. It is copied into the project.")
        guard panel.runModal() == .OK, let file = panel.url else { return nil }
        return .file(source: file.path, contentType: contentType(of: file))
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
