import AppKit

/// A monospaced text view with line numbers and JSON colors. It is the system's text view, set
/// so that it does not turn the quotes of a JSON into typographic ones.
final class NumberedTextView: NSTextView {
    /// A line and where its number goes.
    struct NumberedLine: Equatable {
        let number: Int
        let baseline: CGFloat
    }

    var colored = true {
        didSet {
            if colored != oldValue {
                color()
            }
        }
    }

    /// The room on the left for the numbers.
    private(set) var gutter: CGFloat = 0

    private static let numberFont = NSFont.monospacedDigitSystemFont(
        ofSize: NSFont.smallSystemFontSize,
        weight: .regular
    )

    static func make() -> NumberedTextView {
        // The older text system: it tells where each line is, and colors without touching the text.
        let view = NumberedTextView(usingTextLayoutManager: false)
        view.isRichText = false
        view.allowsUndo = true
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.isAutomaticTextReplacementEnabled = false
        view.isAutomaticSpellingCorrectionEnabled = false
        view.isContinuousSpellCheckingEnabled = false
        view.isGrammarCheckingEnabled = false
        view.smartInsertDeleteEnabled = false
        view.usesFindBar = true
        view.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        view.autoresizingMask = .width
        view.isVerticallyResizable = true
        view.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        view.textContainer?.widthTracksTextView = true
        view.fitGutter()
        return view
    }

    override var string: String {
        get { super.string }
        set {
            super.string = newValue
            textChanged()
        }
    }

    override func didChangeText() {
        textChanged()
        super.didChangeText()
    }

    private func textChanged() {
        fitGutter()
        color()
        needsDisplay = true
    }

    // MARK: - Colors

    /// The part that is colored now: only what is in sight, so that a long text stays quick to
    /// type in.
    private var painted = NSRange()

    override func viewWillDraw() {
        if colored, charactersInSight() != painted {
            color()
        }
        super.viewWillDraw()
    }

    private func color() {
        guard let layoutManager else { return }
        let text = string as NSString
        layoutManager.removeTemporaryAttribute(
            .foregroundColor,
            forCharacterRange: NSRange(location: 0, length: text.length)
        )
        painted = charactersInSight()
        guard colored else { return }
        // A string does not go over a line: the lines in sight are all there is to read.
        let lines = text.lineRange(for: painted)
        for span in JSONSpans.of(text.substring(with: lines)) {
            let range = NSRange(location: lines.location + span.range.location, length: span.range.length)
            guard NSIntersectionRange(range, painted).length > 0 else { continue }
            layoutManager.addTemporaryAttribute(
                .foregroundColor,
                value: Self.color(of: span.kind),
                forCharacterRange: range
            )
        }
    }

    private func charactersInSight() -> NSRange {
        guard let layoutManager, let textContainer else { return NSRange() }
        let sight = visibleRect.isEmpty ? bounds : visibleRect
        let area = sight.offsetBy(dx: -textContainerOrigin.x, dy: -textContainerOrigin.y)
        let glyphs = layoutManager.glyphRange(forBoundingRect: area, in: textContainer)
        return layoutManager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
    }

    private static func color(of kind: JSONSpans.Kind) -> NSColor {
        switch kind {
        case .key: NSColor(resource: .jsonKey)
        case .string: NSColor(resource: .jsonString)
        case .number: NSColor(resource: .jsonNumber)
        case .literal: NSColor(resource: .jsonLiteral)
        case .value: NSColor(resource: .simulated)
        }
    }

    // MARK: - Line numbers

    override var textContainerOrigin: NSPoint {
        NSPoint(x: gutter, y: textContainerInset.height)
    }

    /// Wide enough for the number of the last line.
    private func fitGutter() {
        let lines = string.utf8.count { $0 == UInt8(ascii: "\n") } + 1
        let digits = String(repeating: "0", count: max(2, String(lines).count)) as NSString
        let width = ceil(digits.size(withAttributes: [.font: Self.numberFont]).width) + 18
        guard width != gutter else { return }
        gutter = width
        // The inset is taken from both sides: half of the gutter on each leaves the text its width.
        textContainerInset = NSSize(width: width / 2, height: 6)
    }

    /// The lines that start in `rect`, numbered from the beginning of the text.
    func numberedLines(in rect: NSRect) -> [NumberedLine] {
        guard let layoutManager, let textContainer else { return [] }
        let text = string as NSString
        let top = textContainerOrigin.y
        let area = NSRect(x: 0, y: rect.minY - top, width: textContainer.size.width, height: rect.height)
        let glyphs = layoutManager.glyphRange(forBoundingRect: area, in: textContainer)
        let shown = layoutManager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)

        var lines: [NumberedLine] = []
        var number = 1
        var start = 0
        while start < text.length {
            let line = text.lineRange(for: NSRange(location: start, length: 0))
            if line.location >= NSMaxRange(shown) {
                return lines
            }
            if NSMaxRange(line) > shown.location {
                let glyph = layoutManager.glyphIndexForCharacter(at: line.location)
                let fragment = layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
                let baseline = fragment.minY + layoutManager.location(forGlyphAt: glyph).y
                lines.append(NumberedLine(number: number, baseline: baseline + top))
            }
            number += 1
            start = NSMaxRange(line)
        }
        // The line that is still empty: the only one, or the one after the last return.
        if layoutManager.extraLineFragmentTextContainer != nil {
            let baseline = layoutManager.extraLineFragmentRect.minY + (font?.ascender ?? 0)
            lines.append(NumberedLine(number: number, baseline: baseline + top))
        }
        return lines
    }

    override func drawBackground(in rect: NSRect) {
        super.drawBackground(in: rect)
        let attributes: [NSAttributedString.Key: Any] = [
            .font: Self.numberFont,
            .foregroundColor: NSColor.secondaryLabelColor,
        ]
        for line in numberedLines(in: rect) {
            let number = String(line.number) as NSString
            let width = number.size(withAttributes: attributes).width
            let point = NSPoint(x: gutter - 6 - width, y: line.baseline - Self.numberFont.ascender)
            number.draw(at: point, withAttributes: attributes)
        }
    }
}
