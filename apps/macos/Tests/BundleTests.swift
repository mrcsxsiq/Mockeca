import Foundation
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
}
