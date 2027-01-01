import AppKit
@testable import Mockeca
import Testing

struct JSONSpansTests {
    private func parts(_ text: String) -> [String] {
        JSONSpans.of(text).map { "\($0.kind) \((text as NSString).substring(with: $0.range))" }
    }

    @Test func keysStringsNumbersAndWordsAreToldApart() {
        #expect(parts(#"{"a" : "b: 1", "n":-8.90e+2, "t":[true,null]}"#) == [
            #"key "a""#, #"string "b: 1""#,
            #"key "n""#, "number -8.90e+2",
            #"key "t""#, "literal true", "literal null",
        ])
    }

    @Test func dynamicValuesStandApartInsideAString() {
        #expect(parts(#"["{{uuid}}", "call {{count}}!"]"#) == [
            #"string ""#, "value {{uuid}}", #"string ""#,
            #"string "call "#, "value {{count}}", #"string !""#,
        ])
    }

    @Test func aTextThatIsBeingTypedIsColoredToo() {
        #expect(parts("{\"é😀\": \"open\n 1x 2") == [#"key "é😀""#, #"string "open"#, "number 2"])
    }

    @Test func theCursorIsInAStringBetweenItsQuotesOnly() {
        let text = #"{"a\"b": 1}"#

        #expect(!JSONSpans.isInsideString(1, of: text))
        #expect(JSONSpans.isInsideString(2, of: text))
        #expect(JSONSpans.isInsideString(6, of: text))
        #expect(!JSONSpans.isInsideString(7, of: text))
        #expect(JSONSpans.isInsideString(3, of: "\"ab"))
    }
}

@MainActor
struct JSONTextViewTests {
    private func view(_ text: String, width: CGFloat = 400) -> NumberedTextView {
        let view = NumberedTextView.make()
        view.frame = NSRect(x: 0, y: 0, width: width, height: 300)
        view.string = text
        return view
    }

    private func numbers(_ view: NumberedTextView) -> [Int] {
        view.layoutManager?.ensureLayout(for: view.textContainer!)
        return view.numberedLines(in: view.bounds).map(\.number)
    }

    @Test func eachLineHasItsNumberEvenWhenItWraps() {
        #expect(numbers(view("")) == [1])
        #expect(numbers(view("{\n  \"a\": 1\n}")) == [1, 2, 3])
        #expect(numbers(view("[\n]\n")) == [1, 2, 3])
        #expect(numbers(view("[\"" + String(repeating: "long words ", count: 40) + "\",\n2]")) == [1, 2])
    }

    @Test func theColorsFollowTheTextAndCanBeTurnedOff() {
        let view = view(#"{"a": 1}"#)
        func color(at index: Int) -> NSColor? {
            view.layoutManager?.temporaryAttribute(.foregroundColor, atCharacterIndex: index, effectiveRange: nil)
                as? NSColor
        }

        #expect(color(at: 1) == NSColor(resource: .jsonKey))
        #expect(color(at: 6) == NSColor(resource: .jsonNumber))
        view.colored = false
        #expect(color(at: 1) == nil)
    }

    @Test func formattingIsAnEditThatCanBeUndone() {
        let view = view(#"{"price":8.90}"#)
        let window = NSWindow(contentRect: view.frame, styleMask: .titled, backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.contentView?.addSubview(view)
        let controller = JSONTextController()
        controller.view = view

        controller.replaceAll(with: jsonFormatted(text: view.string) ?? "")
        #expect(view.string == "{\n  \"price\": 8.90\n}")

        view.undoManager?.undo()
        #expect(view.string == #"{"price":8.90}"#)
    }

    @Test func aValueIsInsertedWithQuotesOnlyOutsideAString() throws {
        let uuid = try #require(DynamicValue.all.first { $0.token == "uuid" })
        let view = view(#"{"a": , "b": "id "}"#)
        let controller = JSONTextController()
        controller.view = view

        view.setSelectedRange(NSRange(location: 6, length: 0))
        controller.insert(uuid)
        view.setSelectedRange((view.string as NSString).range(of: "id "))
        view.setSelectedRange(NSRange(location: NSMaxRange(view.selectedRange()), length: 0))
        controller.insert(uuid)

        #expect(view.string == #"{"a": "{{uuid}}", "b": "id {{uuid}}"}"#)
    }

    @Test func theEngineFillsInEveryValueThatIsOffered() {
        for value in DynamicValue.all {
            #expect(!jsonPreview(text: "\"\(value.placeholder)\"").contains("{{"), "\(value.token)")
        }
    }
}
