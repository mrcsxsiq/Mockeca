import Foundation

/// The list of projects, and making one.
extension Capture {
    func card(of entry: ProjectList.Entry) async -> ProjectCard? {
        let path = entry.folder.path
        return await Task.detached { projectCard(folder: path) }.value
    }

    /// Makes the project in the folder of Mockeca in the home of the user, and opens it. One
    /// that is there already is not taken over.
    ///
    /// Returns why it was not made, if it was not: the list of projects says it itself, as it
    /// covers the window.
    func create(_ project: NewProject, in home: URL = .homeDirectory) async -> String? {
        let folder = project.folder(in: home)
        guard let engine, project.valid else {
            return String(localized: "The project cannot be made now.")
        }
        guard !FileManager.default.fileExists(atPath: folder.path) else {
            return String(localized: "There is a project with this name already.")
        }
        let hosts = project.hostList
        let path = folder.path
        do {
            try await Task.detached { try engine.createProject(folder: path, hosts: hosts) }.value
        } catch {
            return message(of: error)
        }
        await open(folder)
        return nil
    }
}
