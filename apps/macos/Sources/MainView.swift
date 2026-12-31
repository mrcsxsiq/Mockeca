import SwiftUI

struct MainView: View {
    var body: some View {
        ContentUnavailableView(
            "Waiting for the first request",
            systemImage: "arrow.left.arrow.right"
        )
        .frame(minWidth: 720, minHeight: 480)
    }
}

#Preview {
    MainView()
}
