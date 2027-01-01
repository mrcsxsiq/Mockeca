import AppKit

/// Which sides of a request stop.
struct StopSides: Equatable {
    var request = false
    var response = false

    var any: Bool {
        request || response
    }
}

extension Set<Breakpoint> {
    func sides(of breakpoint: Breakpoint) -> StopSides {
        StopSides(
            request: contains(breakpoint.atResponse(false)),
            response: contains(breakpoint.atResponse(true))
        )
    }

    /// Where there is a breakpoint, once each whatever its sides, in the order of the list.
    var places: [Breakpoint] {
        Set(map { $0.atResponse(false) }).sorted {
            ($0.path, $0.method, $0.host) < ($1.path, $1.method, $1.host)
        }
    }
}

/// The marker of the gutter: it points into the server for a request, back to the app for a
/// response, and both ways for the two.
enum BreakpointMark {
    static let size = NSSize(width: 15, height: 10)

    /// Only an outline when nothing stops, where clicking sets one.
    static func image(_ sides: StopSides) -> NSImage {
        let image = NSImage(size: size, flipped: false) { bounds in
            let path = outline(sides, in: sides.any ? bounds : bounds.insetBy(dx: 0.5, dy: 0.5))
            NSColor.black.set()
            if sides.any {
                path.fill()
            } else {
                path.stroke()
            }
            return true
        }
        // Takes the color of what shows it.
        image.isTemplate = true
        return image
    }

    private static func outline(_ sides: StopSides, in box: NSRect) -> NSBezierPath {
        func point(_ across: CGFloat, _ upward: CGFloat) -> NSPoint {
            NSPoint(x: box.minX + box.width * across, y: box.minY + box.height * upward)
        }
        let corners = switch (sides.request, sides.response) {
        case (true, true):
            [point(0.22, 0), point(0.78, 0), point(1, 0.5), point(0.78, 1), point(0.22, 1), point(0, 0.5)]
        case (false, true):
            [point(1, 0), point(0.3, 0), point(0, 0.5), point(0.3, 1), point(1, 1)]
        default:
            [point(0, 0), point(0.7, 0), point(1, 0.5), point(0.7, 1), point(0, 1)]
        }
        let path = NSBezierPath()
        path.move(to: corners[0])
        corners.dropFirst().forEach(path.line)
        path.close()
        return path
    }
}
