import CoreImage.CIFilterBuiltins
import SwiftUI

/// A code for the camera of a phone to open an address.
enum QRCode {
    /// `nil` when the text does not fit in a code.
    static func image(of text: String) -> CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        // A module of the code is one pixel: scaled here, it stays sharp however it is drawn.
        guard let code = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 12, y: 12)) else {
            return nil
        }
        return CIContext().createCGImage(code, from: code.extent)
    }
}

struct QRCodeView: View {
    let text: String

    var body: some View {
        if let image = QRCode.image(of: text) {
            Image(decorative: image, scale: 1)
                // Each module of the code stays a sharp square.
                .interpolation(.none)
                .resizable()
                .scaledToFit()
                .padding(10)
                // Cameras read dark on light, whatever the appearance.
                .background(.white, in: RoundedRectangle(cornerRadius: 8))
        }
    }
}
