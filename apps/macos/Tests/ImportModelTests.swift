import Foundation
@testable import Mockeca
import Testing

/// Stands for the engine: answers with a preview and notes what was added.
@MainActor
final class FakeImport {
    struct Refused: Error {}

    var found = ImportPreview(
        items: [
            ImportItem(
                method: "GET", host: "api.example.com", path: "/v1/orders", responses: 9,
                statuses: [200, 401], headers: 0, hasBody: false, exists: true
            ),
            ImportItem(
                method: "POST", host: "", path: "/v1/payments", responses: 0,
                statuses: [], headers: 2, hasBody: true, exists: false
            ),
        ],
        requests: 10, tokens: 3, cookies: 2, skipped: 1
    )
    var refuses = false
    var read: [String] = []
    var added: [[ImportChoice]] = []

    var actions: ImportActions {
        ImportActions(
            preview: { _, text in
                self.read.append(text)
                if self.refuses {
                    throw Refused()
                }
                return self.found
            },
            add: { _, _, choices in
                if self.refuses {
                    throw Refused()
                }
                self.added.append(choices)
            }
        )
    }
}

@MainActor
struct ImportModelTests {
    let engine = FakeImport()

    func model() -> ImportModel {
        let model = ImportModel()
        model.actions = engine.actions
        return model
    }

    private func file(_ text: String) throws -> URL {
        let file = FileManager.default.temporaryDirectory.appending(path: "mockeca-\(UUID()).har")
        try text.write(to: file, atomically: true, encoding: .utf8)
        return file
    }

    @Test func aFileIsReadAndItsChosenItemsAreAddedAsAsked() async throws {
        let model = model()
        let har = try file("{}")
        defer { try? FileManager.default.removeItem(at: har) }

        await model.read(har)
        model.ways[0] = .replace
        let added = await model.add()

        #expect(model.fileName == har.lastPathComponent)
        #expect(engine.read == ["{}"])
        #expect(added)
        #expect(engine.added == [[ImportChoice(item: 0, way: .replace), ImportChoice(item: 1, way: .merge)]])
    }

    @Test func whatIsUncheckedIsNotAdded() async {
        let model = model()
        await model.pick(.curl)
        model.command = "curl https://api.example.com/v1/orders"
        await model.refresh()

        model.unchecked = [0, 1]
        let added = await model.add()

        #expect(!added)
        #expect(model.chosen.isEmpty)
        #expect(engine.added.isEmpty)
    }

    @Test func whatCannotBeReadIsSaidAndAnEmptyCommandSaysNothing() async {
        let model = model()
        engine.refuses = true
        await model.pick(.curl)
        #expect(model.problem == nil)

        model.command = "wget"
        await model.refresh()

        #expect(model.problem == "No cURL command with an address was found here.")
        #expect(model.items.isEmpty)
        model.command = "  "
        await model.refresh()
        #expect(model.problem == nil)
    }

    @Test func aFileThatIsNotTextOrNotAHarSaysSo() async throws {
        let model = model()
        await model.read(URL(filePath: "/nonexistent/file.har"))
        #expect(model.problem == "The file could not be read as text.")

        engine.refuses = true
        let har = try file("nothing")
        defer { try? FileManager.default.removeItem(at: har) }
        await model.read(har)

        #expect(model.problem == "This is not a HAR file with HTTP requests.")
    }

    @Test func eachFormatKeepsItsOwnFileAndHasItsOwnRefusal() async throws {
        let model = model()
        let har = try file("{}")
        defer { try? FileManager.default.removeItem(at: har) }
        await model.read(har)

        await model.pick(.postman)
        #expect(model.fileName == nil)
        #expect(model.items.isEmpty)
        engine.refuses = true
        await model.read(har)
        #expect(model.problem == "This is not a Postman collection of version 2.")
        await model.pick(.openApi)
        await model.read(har)
        #expect(model.problem == "This is not an OpenAPI 3 file.")

        engine.refuses = false
        await model.pick(.har)
        #expect(model.fileName == har.lastPathComponent)
        #expect(model.items.count == 2)
    }

    @Test func aFailureToAddKeepsTheSheetAndEachSourceHasItsOwnText() async throws {
        let model = model()
        let har = try file("{}")
        defer { try? FileManager.default.removeItem(at: har) }
        await model.read(har)
        engine.refuses = true

        let added = await model.add()

        #expect(!added)
        #expect(model.problem != nil)
        engine.refuses = false
        await model.pick(.curl)
        #expect(model.items.isEmpty)
        model.reset()
        #expect(model.source == .har)
        #expect(model.fileName == nil)
        #expect(model.text.isEmpty)
    }
}
