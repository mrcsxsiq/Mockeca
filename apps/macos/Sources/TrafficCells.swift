import AppKit

// The cells place their views themselves: with constraints, a new row takes three times as long,
// and rows come in many times a second.

private extension NSView {
    /// Puts `view` at `left`, as tall as its content and in the middle. Both are of what is seen: a
    /// text field is a little wider than its text, and a button than its shape.
    func place(_ view: NSView, left: CGFloat, width: CGFloat) {
        let height = view.intrinsicContentSize.height
        let seen = NSRect(x: left, y: ((bounds.height - height) / 2).rounded(), width: width, height: height)
        view.frame = view.frame(forAlignmentRect: seen)
    }
}

/// A cell of text. Its colour follows the selection, also when the colour is its own.
class TextCell: NSTableCellView {
    let label = NSTextField(labelWithString: "")
    private var color = NSColor.labelColor

    override init(frame: NSRect) {
        super.init(frame: frame)
        label.lineBreakMode = .byTruncatingTail
        addSubview(label)
        textField = label
    }

    @available(*, unavailable)
    required init?(coder _: NSCoder) {
        fatalError("not loaded from a file")
    }

    func show(
        _ text: String,
        color: NSColor = .labelColor,
        font: NSFont = .systemFont(ofSize: 13),
        help: String? = nil
    ) {
        label.stringValue = text
        label.font = font
        toolTip = help
        self.color = color
        tint()
        needsLayout = true
    }

    override func layout() {
        super.layout()
        place(label, left: 0, width: bounds.width)
    }

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { tint() }
    }

    private func tint() {
        label.textColor = backgroundStyle == .emphasized ? .alternateSelectedControlTextColor : color
    }
}

/// The path of a request and its host, or a host that is not read and what to do about it.
final class PathCell: NSTableCellView {
    private let first = NSTextField(labelWithString: "")
    private let second = NSTextField(labelWithString: "")
    private let read = NSButton(title: String(localized: "Read"), target: nil, action: nil)
    private var onRead: () -> Void = {}
    /// Whether the second line says that something is wrong.
    private var warns = false

    override init(frame: NSRect) {
        super.init(frame: frame)
        first.lineBreakMode = .byTruncatingMiddle
        second.lineBreakMode = .byTruncatingTail
        read.controlSize = .small
        read.bezelStyle = .push
        read.target = self
        read.action = #selector(readClicked)
        addSubview(first)
        addSubview(second)
        addSubview(read)
        textField = first
    }

    @available(*, unavailable)
    required init?(coder _: NSCoder) {
        fatalError("not loaded from a file")
    }

    func show(_ row: TrafficRow, onRead: @escaping () -> Void) {
        self.onRead = onRead
        read.isHidden = true
        warns = false
        switch row.outcome {
        case .notRead:
            first.stringValue = row.host
            second.stringValue = String(localized: "Not read")
            toolTip = String(localized: "Decrypt \(row.host) from its next connection on")
            offer(String(localized: "Read"))
        case .refused:
            first.stringValue = row.host
            second.stringValue = String(localized: "Refused")
            toolTip = String(localized: "Select the row to see why \(row.host) was refused")
            warns = true
            offer(String(localized: "Pass Through"))
        case .readFromNowOn:
            first.stringValue = row.host
            second.stringValue = String(localized: "Read from now on")
            toolTip = nil
        default:
            first.stringValue = row.path
            second.stringValue = row.host
            toolTip = "\(row.host)\(row.path)"
        }
        tint()
        needsLayout = true
    }

    private func offer(_ title: String) {
        read.title = title
        read.isHidden = false
    }

    /// The host gives way to the path, and both to the button. What is wrong with a host is
    /// said whole, and it is its name that gives way.
    override func layout() {
        super.layout()
        let gap: CGFloat = 6
        let button = read.isHidden ? 0 : read.intrinsicContentSize.width
        let room = max(0, bounds.width - (button > 0 ? button + gap : 0))
        let note = second.intrinsicContentSize.width.rounded(.up)
        let path = min(first.intrinsicContentSize.width.rounded(.up), max(0, warns ? room - note - gap : room))
        let host = min(note, max(0, room - path - gap))
        place(first, left: 0, width: path)
        place(second, left: path + gap, width: host)
        if button > 0 {
            place(read, left: path + gap + host + gap, width: button)
        }
    }

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { tint() }
    }

    private func tint() {
        let selected = backgroundStyle == .emphasized
        first.textColor = selected ? .alternateSelectedControlTextColor : .labelColor
        let quiet: NSColor = warns ? .systemRed : .tertiaryLabelColor
        second.textColor = selected ? .alternateSelectedControlTextColor : quiet
    }

    @objc private func readClicked() {
        onRead()
    }
}

/// Anything simulated is orange, with what simulated it.
final class TagCell: NSTableCellView {
    private let tagView = TagView()

    override init(frame: NSRect) {
        super.init(frame: frame)
        addSubview(tagView)
        textField = tagView.label
    }

    @available(*, unavailable)
    required init?(coder _: NSCoder) {
        fatalError("not loaded from a file")
    }

    func show(_ name: String, help: String) {
        tagView.label.stringValue = name
        toolTip = help
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let text = tagView.label.intrinsicContentSize
        let width = min(text.width.rounded(.up) + 12, bounds.width)
        let height = text.height + 2
        tagView.frame = NSRect(x: 0, y: ((bounds.height - height) / 2).rounded(), width: width, height: height)
        let label = NSRect(x: 6, y: 1, width: max(0, width - 12), height: text.height)
        tagView.label.frame = tagView.label.frame(forAlignmentRect: label)
        tagView.needsDisplay = true
    }
}

private final class TagView: NSView {
    let label = NSTextField(labelWithString: "")

    override init(frame: NSRect) {
        super.init(frame: frame)
        label.font = .systemFont(ofSize: 12, weight: .medium)
        label.textColor = NSColor(resource: .simulated)
        label.lineBreakMode = .byTruncatingTail
        addSubview(label)
    }

    @available(*, unavailable)
    required init?(coder _: NSCoder) {
        fatalError("not loaded from a file")
    }

    /// Drawn, and not a layer, so that the colour follows light and dark.
    override func draw(_: NSRect) {
        NSColor(resource: .simulatedBackground).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 5, yRadius: 5).fill()
    }
}

/// The gutter of a row: a tag, filled where requests like it are held.
final class BreakpointCell: NSTableCellView {
    private static let side: CGFloat = 16

    let button = NSButton()
    private(set) var sides = StopSides()
    private var hovering = false
    private var onToggle: () -> Void = {}

    override init(frame: NSRect) {
        super.init(frame: frame)
        button.isBordered = false
        button.imagePosition = .imageOnly
        button.setButtonType(.momentaryChange)
        button.target = self
        button.action = #selector(clicked)
        addSubview(button)
        addTrackingArea(NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
            owner: self
        ))
    }

    @available(*, unavailable)
    required init?(coder _: NSCoder) {
        fatalError("not loaded from a file")
    }

    func show(path: String, sides: StopSides, onToggle: @escaping () -> Void) {
        self.sides = sides
        self.onToggle = onToggle
        let label = sides.any
            ? String(localized: "Remove breakpoint from \(path)")
            : String(localized: "Stop at \(path)")
        button.setAccessibilityLabel(label)
        toolTip = label
        draw()
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let side = Self.side
        button.frame = NSRect(
            x: ((bounds.width - side) / 2).rounded(),
            y: ((bounds.height - side) / 2).rounded(),
            width: side,
            height: side
        )
    }

    override func mouseEntered(with _: NSEvent) {
        hovering = true
        draw()
    }

    override func mouseExited(with _: NSEvent) {
        hovering = false
        draw()
    }

    private func draw() {
        // The pointer over an empty place shows what a click sets.
        let shown = !sides.any && hovering ? StopSides(request: true) : sides
        button.image = BreakpointMark.image(shown)
        button.contentTintColor = sides.any ? .controlAccentColor : .quaternaryLabelColor
    }

    @objc private func clicked() {
        onToggle()
    }
}
