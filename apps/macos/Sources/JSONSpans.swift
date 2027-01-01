import Foundation

/// Where the parts of a JSON text are, to color them. It reads any text, JSON or not, so that
/// the colors stay while it is being typed.
enum JSONSpans {
    enum Kind: Equatable {
        case key, string, number, literal
        /// A dynamic value inside a string, such as `{{uuid}}`.
        case value
    }

    struct Span: Equatable {
        /// In UTF-16 units, as the text views count.
        let range: NSRange
        let kind: Kind
    }

    static func of(_ text: String) -> [Span] {
        let units = Array(text.utf16)
        var spans: [Span] = []
        var index = 0
        while index < units.count {
            if units[index] == quote {
                let (end, closed) = endOfString(units, from: index)
                if closed, isKey(units, after: end) {
                    spans.append(span(index, end, .key))
                } else {
                    spans += string(units, from: index, to: end)
                }
                index = end
            } else if isWord(units[index]) {
                let end = units[index...].firstIndex { !isWord($0) } ?? units.count
                if let kind = kind(of: units[index ..< end]) {
                    spans.append(span(index, end, kind))
                }
                index = end
            } else {
                index += 1
            }
        }
        return spans
    }

    /// Whether what is typed at `location` is between the quotes of a string.
    static func isInsideString(_ location: Int, of text: String) -> Bool {
        let units = Array(text.utf16)
        var index = 0
        while index < min(location, units.count) {
            guard units[index] == quote else {
                index += 1
                continue
            }
            let (end, closed) = endOfString(units, from: index)
            if location < end || (!closed && location == end) {
                return true
            }
            index = end
        }
        return false
    }

    private static let quote = unit("\"")

    private static func unit(_ scalar: Unicode.Scalar) -> UInt16 {
        UInt16(truncatingIfNeeded: scalar.value)
    }

    private static func span(_ start: Int, _ end: Int, _ kind: Kind) -> Span {
        Span(range: NSRange(location: start, length: end - start), kind: kind)
    }

    /// The unit after the string that opens at `start`, and whether its quote is there. One
    /// that is not closed ends with its line.
    private static func endOfString(_ units: [UInt16], from start: Int) -> (Int, Bool) {
        var index = start + 1
        while index < units.count, units[index] != unit("\n") {
            if units[index] == unit("\\") {
                index += 2
            } else if units[index] == quote {
                return (index + 1, true)
            } else {
                index += 1
            }
        }
        return (min(index, units.count), false)
    }

    private static func isKey(_ units: [UInt16], after end: Int) -> Bool {
        let space: Set<UInt16> = [9, 10, 13, 32]
        return units[end...].first { !space.contains($0) } == unit(":")
    }

    /// A string that is a value, with its dynamic values apart.
    private static func string(_ units: [UInt16], from start: Int, to end: Int) -> [Span] {
        let opening = unit("{"), closing = unit("}")
        var spans: [Span] = []
        var plain = start
        var index = start
        while index + 1 < end {
            guard units[index] == opening, units[index + 1] == opening,
                  let close = (index + 2 ..< end - 1).first(where: { units[$0] == closing && units[$0 + 1] == closing })
            else {
                index += 1
                continue
            }
            if index > plain {
                spans.append(span(plain, index, .string))
            }
            spans.append(span(index, close + 2, .value))
            index = close + 2
            plain = index
        }
        if end > plain {
            spans.append(span(plain, end, .string))
        }
        return spans
    }

    /// A unit of a number or of a word.
    private static func isWord(_ unit: UInt16) -> Bool {
        guard let scalar = Unicode.Scalar(unit), scalar.isASCII else { return false }
        return scalar.properties.isAlphabetic || ("0" ... "9").contains(scalar) || "+-._".unicodeScalars
            .contains(scalar)
    }

    private static func kind(of word: ArraySlice<UInt16>) -> Kind? {
        let text = String(decoding: word, as: UTF16.self)
        if text == "true" || text == "false" || text == "null" {
            return .literal
        }
        let first = text.first == "-" ? text.dropFirst().first : text.first
        return first?.isNumber == true && Double(text) != nil ? .number : nil
    }
}
