import AppKit
@testable import Mockeca
import SwiftUI
import Testing

/// The projects of this Mac, and the screen that lists them.
@MainActor
struct ProjectListTests {
    private let suite = "ProjectListTests-\(UUID().uuidString)"

    private func folder(_ name: String) -> URL {
        URL(filePath: "/tmp/\(name).mockeca", directoryHint: .isDirectory)
    }

    @Test func theLastOneOpenedComesFirstAndIsKept() throws {
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let list = ProjectList(defaults: defaults)
        list.opened(folder("Books"), at: Date(timeIntervalSince1970: 1))
        list.opened(folder("Clinic"), at: Date(timeIntervalSince1970: 2))
        list.opened(folder("Books"), at: Date(timeIntervalSince1970: 3))

        let kept = ProjectList(defaults: defaults)
        #expect(kept.entries.map(\.name) == ["Books", "Clinic"])

        try kept.remove(#require(kept.entries.first))
        #expect(ProjectList(defaults: defaults).entries.map(\.name) == ["Clinic"])
    }

    @Test func aNameIsThatOfAFolder() {
        let home = URL(filePath: "/home/someone", directoryHint: .isDirectory)
        var project = NewProject(name: "  Corner Market ", hosts: "api.example.com,  *.example.org")
        #expect(project.valid)
        #expect(project.folder(in: home).path == "/home/someone/Mockeca/Corner Market.mockeca")
        #expect(project.hostList == ["api.example.com", "*.example.org"])

        for name in ["", "  ", ".hidden", "a/b", "a:b"] {
            project.name = name
            #expect(!project.valid, "\(name)")
        }
        #expect(project.folder(in: home).lastPathComponent == "new-project.mockeca")
    }

    private func texts(in view: NSView) -> [String] {
        let own = (view as? NSTextView)?.string ?? (view as? NSTextField)?.stringValue
        return [own].compactMap(\.self) + view.subviews.flatMap { texts(in: $0) }
    }

    @Test func theScreenReadsEachProjectItLists() async throws {
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let list = ProjectList(defaults: defaults)
        list.opened(folder("Books"))
        var read: [String] = []
        let view = ProjectsView(
            projects: list,
            open: folder("Books"),
            card: {
                read.append($0.name)
                return ProjectCard(hosts: ["api.example.com"], endpoints: 2, rules: 1)
            },
            choose: { _ in },
            create: { _ in nil },
            close: {}
        )
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 560),
            styleMask: .titled,
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view)
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        for _ in 0 ..< 500 where read.isEmpty {
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(read == ["Books"])
    }

    @Test func nothingIsMadeWithoutTheEngine() async {
        let capture = Capture()
        let failure = await capture.create(NewProject(name: "Books"))
        #expect(failure != nil)
    }
}
