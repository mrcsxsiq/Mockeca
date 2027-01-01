import AppKit
@testable import Mockeca
import Testing

struct BundleTests {
    @Test func appKeepsItsBundleIdentifier() {
        #expect(Bundle.main.bundleIdentifier == "app.mockeca")
    }

    @Test func engineAndAppShareTheVersion() {
        let appVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String

        #expect(engineVersion() == appVersion)
    }

    @Test func appHasItsIcon() {
        #expect(Bundle.main.object(forInfoDictionaryKey: "CFBundleIconName") as? String == "AppIcon")
    }

    @Test(arguments: ["MenuBarCapturing", "MenuBarPaused"])
    func menuBarImagesAreTemplates(name: String) throws {
        let image = try #require(Bundle.main.image(forResource: name))

        #expect(image.isTemplate)
    }
}
