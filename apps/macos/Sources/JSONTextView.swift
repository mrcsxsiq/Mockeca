import SwiftUI

/// What the buttons of the editor ask of the text, done as an edit of the user, so that it can
/// be undone.
@MainActor
final class JSONTextController {
    weak var view: NSTextView?

    func replaceAll(with text: String) {
        guard let view else { return }
        view.insertText(text, replacementRange: NSRange(location: 0, length: (view.string as NSString).length))
        view.setSelectedRange(NSRange(location: 0, length: 0))
        view.scrollRangeToVisible(view.selectedRange())
    }

    /// Puts the value where the cursor is, in quotes when it is not inside a string already.
    func insert(_ value: DynamicValue) {
        guard let view else { return }
        let selection = view.selectedRange()
        let inside = JSONSpans.isInsideString(selection.location, of: view.string)
        view.insertText(inside ? value.placeholder : "\"\(value.placeholder)\"", replacementRange: selection)
        view.window?.makeFirstResponder(view)
    }
}

struct JSONTextView: NSViewRepresentable {
    @Binding var text: String
    /// What the text is, for VoiceOver.
    let label: String
    var colored = true
    var editable = true
    var controller: JSONTextController?

    func makeCoordinator() -> Coordinator {
        Coordinator(text: $text)
    }

    func makeNSView(context: Context) -> NSScrollView {
        let view = NumberedTextView.make()
        view.delegate = context.coordinator
        view.string = text
        view.setAccessibilityLabel(label)
        controller?.view = view
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.documentView = view
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let view = scroll.documentView as? NumberedTextView else { return }
        context.coordinator.text = $text
        if view.string != text {
            view.string = text
        }
        view.isEditable = editable
        view.colored = colored
    }

    final class Coordinator: NSObject, NSTextViewDelegate {
        var text: Binding<String>

        init(text: Binding<String>) {
            self.text = text
        }

        func textDidChange(_ notification: Notification) {
            guard let view = notification.object as? NSTextView else { return }
            text.wrappedValue = view.string
        }
    }
}
