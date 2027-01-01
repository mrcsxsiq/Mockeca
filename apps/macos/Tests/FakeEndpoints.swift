import Foundation
@testable import Mockeca

/// A project with two endpoints, which keeps what the screen writes.
@MainActor
final class FakeEndpoints {
    var endpoints = [
        FakeEndpoints.endpoint("get-orders", "GET", "/v1/orders", answer: .mock(id: "empty")),
        FakeEndpoints.endpoint("post-payments", "POST", "/v1/payments", answer: .real),
    ]
    var mocks: [String: MockDetails] = [
        "empty": FakeEndpoints.details("empty", "Empty list", body: #"{"total": 0}"#),
    ]
    private(set) var written: [String] = []
    /// What the panel of files answers.
    var picked: NewContent?
    var recorded: [String: [RecordingInfo]] = [:]
    /// What a new endpoint or response is refused with.
    var refusal: String?

    static func endpoint(
        _ id: String,
        _ method: String,
        _ path: String,
        answer: NextAnswer,
        matching: MatchBy = .path
    ) -> EndpointInfo {
        EndpointInfo(
            id: id,
            host: nil,
            request: EndpointRequest(
                method: method,
                path: path,
                matching: matching,
                stopsRequest: false,
                stopsResponse: false
            ),
            answer: answer,
            mode: .fixed,
            mocks: id == "get-orders" ? [MockChoice(id: "empty", name: "Empty list", status: 200)] : []
        )
    }

    static func details(_ id: String, _ name: String, body: String) -> MockDetails {
        MockDetails(
            id: id,
            name: name,
            delayMs: 0,
            status: 200,
            headers: [NameValue(name: "content-type", value: "application/json")],
            body: body,
            file: nil,
            failure: nil,
            once: false
        )
    }

    private func add(_ id: String, _ name: String, to endpoint: String, status: UInt16) {
        mocks[id] = Self.details(id, name, body: "{}")
        change(endpoint) {
            $0.mocks.removeAll { $0.id == id }
            $0.mocks.append(MockChoice(id: id, name: name, status: status))
        }
    }

    private func made(
        _ response: NewResponse,
        in endpoint: String,
        answers: Bool
    ) -> Result<MockRef, EditProblem> {
        written.append("respond \(endpoint) \(answers)")
        add("made", response.name, to: endpoint, status: response.status)
        if answers {
            change(endpoint) { $0.answer = .mock(id: "made") }
        }
        return .success(MockRef(endpoint: endpoint, mock: "made"))
    }

    private func details(of recording: RecordingRef) -> RecordingDetails? {
        recorded[recording.endpoint]?.first { $0.id == recording.recording }.map { info in
            RecordingDetails(
                status: info.status,
                recordedAtMs: info.recordedAtMs,
                headers: [NameValue(name: "content-type", value: "application/json")],
                body: #"{"total": 1}"#,
                request: "GET /v1/orders HTTP/1.1"
            )
        }
    }

    private func change(_ id: String, _ edit: (inout EndpointInfo) -> Void) {
        guard let index = endpoints.firstIndex(where: { $0.id == id }) else { return }
        edit(&endpoints[index])
    }

    var actions: EndpointActions {
        EndpointActions(
            list: { self.endpoints },
            mock: { self.mocks[$0.mock] },
            change: { id, request in
                self.written.append("change \(id) \(request.path)")
                self.change(id) { $0.request = request }
            },
            answer: { id, answer in
                self.written.append("answer \(id)")
                self.change(id) { $0.answer = answer }
            },
            remove: { id in
                self.written.append("remove \(id)")
                self.endpoints.removeAll { $0.id == id }
            },
            changeMock: { endpoint, mock in
                self.written.append("mock \(endpoint) \(mock.id) \(mock.status) \(mock.name)")
                self.mocks[mock.id] = mock
            },
            removeMock: { mock in
                self.written.append("remove mock \(mock.mock)")
                self.mocks[mock.mock] = nil
                self.change(mock.endpoint) {
                    $0.mocks.removeAll { $0.id == mock.mock }
                    // As the engine does: what answered with it has no mock any more.
                    if $0.answer == .mock(id: mock.mock) {
                        $0.answer = .unmatched
                    }
                }
            },
            sequence: { id, steps, restarts in
                self.written.append("sequence \(id)")
                self.change(id) {
                    $0.mode = .sequence(steps: steps, restarts: restarts)
                    $0.answer = .sequence
                }
            },
            random: { id, shares in
                self.written.append("random \(id)")
                self.change(id) {
                    $0.mode = .random(shares: shares)
                    $0.answer = .random
                }
            },
            restart: { self.written.append("restart \($0)") },
            content: { mock, content in
                self.written.append("content \(mock.mock)")
                guard var details = self.mocks[mock.mock] else { return }
                details.failure = content == .timeout ? .timeout : content == .noConnection ? .noConnection : nil
                if case let .file(source, _) = content {
                    details.file = "files/\((source as NSString).lastPathComponent)"
                    details.body = nil
                }
                self.mocks[mock.mock] = details
            },
            chooseFile: { self.picked },
            fileSize: { _ in 84000 },
            recordings: { self.recorded[$0] ?? [] },
            recording: { self.details(of: $0) },
            removeRecording: { recording in
                self.written.append("forget \(recording.recording)")
                self.recorded[recording.endpoint]?.removeAll { $0.id == recording.recording }
            },
            mockRecording: { recording, name in
                let id = "copy-\(recording.recording)"
                self.written.append("mock \(recording.recording)")
                self.add(id, name, to: recording.endpoint, status: 200)
                return MockRef(endpoint: recording.endpoint, mock: id)
            },
            createEndpoint: { method, path, response in
                if let refusal = self.refusal {
                    return .failure(EditProblem(message: refusal))
                }
                self.endpoints.append(Self.endpoint("new-endpoint", method, path, answer: .real))
                return self.made(response, in: "new-endpoint", answers: true)
            },
            createResponse: { endpoint, response, answers in
                self.made(response, in: endpoint, answers: answers)
            }
        )
    }
}
