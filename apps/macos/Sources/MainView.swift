import SwiftUI

struct MainView: View {
    var body: some View {
        ContentUnavailableView {
            Label("Waiting for the first request", systemImage: "arrow.left.arrow.right")
        } description: {
            Text("Engine \(engineVersion())")
        }
        .frame(minWidth: 720, minHeight: 480)
    }
}

#Preview {
    MainView()
}

func probeFunction()  {
    let value:Any = 1
    print(value as! Int)
}
