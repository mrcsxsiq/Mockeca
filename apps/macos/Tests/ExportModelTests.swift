import Foundation
@testable import Mockeca
import Testing

/// Stands for the engine and the save panel.
@MainActor
final class FakeExport {
    struct Refused: Error {}

    var destination: URL? = URL(filePath: "/tmp/Corner Market.mockeca")
    var refuses = false
    var written: [(format: ExportFormat, include: ExportInclude)] = []

    var actions: ExportActions {
        ExportActions(
            destination: { _ in self.destination },
            export: { format, include, _ in
                if self.refuses {
                    throw Refused()
                }
                self.written.append((format, include))
            }
        )
    }
}

@MainActor
struct ExportModelTests {
    let engine = FakeExport()

    func model() -> ExportModel {
        let model = ExportModel()
        model.actions = engine.actions
        return model
    }

    @Test func aFolderGoesWithEverythingThatWasNotTakenOut() async {
        let model = model()
        model.set(.rules, wanted: false)

        let done = await model.export()

        #expect(done)
        #expect(engine.written.map(\.format) == [.folder])
        #expect(engine.written.first?.include == ExportInclude(
            recordings: true, mocks: true, rules: false, scenarios: true
        ))
    }

    @Test func eachFormatOffersOnlyWhatItHasRoomFor() async {
        let model = model()
        model.format = .openApi
        #expect(ExportPart.allCases.filter(model.offers) == [.recordings, .mocks])

        model.format = .har
        #expect(ExportPart.allCases.filter(model.offers) == [.recordings])
        #expect(ExportPart.allCases.filter(model.includes) == [.recordings])

        model.set(.recordings, wanted: false)
        #expect(!model.ready)
        let done = await model.export()
        #expect(!done)
        #expect(engine.written.isEmpty)
        model.set(.recordings, wanted: true)
        #expect(model.ready)
    }

    @Test func givingUpAtThePanelWritesNothingAndAFailureIsSaid() async {
        let model = model()
        let place = engine.destination
        engine.destination = nil
        let givenUp = await model.export()
        #expect(!givenUp)
        #expect(model.problem == nil)

        engine.destination = place
        engine.refuses = true
        let refused = await model.export()

        #expect(!refused)
        #expect(model.problem != nil)
        model.format = .openApi
        #expect(model.problem == nil)
        model.set(.mocks, wanted: false)
        model.reset()
        #expect(model.format == .folder)
        #expect(model.includes(.mocks))
    }

    @Test func theWordsOfTheEngineAreSaidAsTheyAre() {
        let refusal = EngineError.Failed(message: "there is no recorded response to export")

        #expect(refusal.said == "there is no recorded response to export")
    }
}
