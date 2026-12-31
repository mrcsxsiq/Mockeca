import SwiftUI

@main
struct MockecaApp: App {
    var body: some Scene {
        Window("Mockeca", id: "main") {
            MainView()
        }
        .defaultSize(width: 1440, height: 800)
    }
}
