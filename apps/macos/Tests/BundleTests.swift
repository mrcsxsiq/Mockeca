import Foundation
@testable import Mockeca
import Testing

struct BundleTests {
    @Test func appKeepsItsBundleIdentifier() {
        #expect(Bundle.main.bundleIdentifier == "app.mockeca")
    }
}
