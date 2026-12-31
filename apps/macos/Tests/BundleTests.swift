import Foundation
import Testing

@testable import Mockeca

struct BundleTests {
    @Test func appKeepsItsBundleIdentifier() {
        #expect(Bundle.main.bundleIdentifier == "app.mockeca")
    }
}
