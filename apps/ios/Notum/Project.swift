import Foundation

enum ProjectError: LocalizedError {
    case invalidFolder, invalidMember, changed, invalidSource

    case diagnostic(String)

    var errorDescription: String? {
        switch self {
        case .diagnostic(let message): message
        case .invalidFolder:
            "The project is unavailable. Choose a local folder in Files."
        case .invalidMember:
            "Choose a regular manuscript inside this project. Links are not supported."
        case .invalidSource:
            "Choose a UTF-8 .notum, .md or .markdown file up to 16 MiB."
        case .changed:
            "The file changed elsewhere. Your edits are still open. Use Save as to keep a separate copy."
        }
    }
}

extension URL {
    var isMarkdown: Bool { ["md", "markdown"].contains(pathExtension.lowercased()) }
    var isManuscript: Bool { pathExtension == "notum" || isMarkdown }
}

// Own the security scope for the entire lifetime of open documents and any
// in-flight compiler call, even if the browser sheet has already disappeared.
final class ProjectFolder: Identifiable, Sendable {
    let url: URL
    private let scoped: Bool

    init(_ url: URL) {
        self.url = url
        scoped = url.startAccessingSecurityScopedResource()
    }

    deinit {
        if scoped { url.stopAccessingSecurityScopedResource() }
    }

    // Don't resolve symlinks or infer a folder grant from a single-file URL.
    // The Rust compiler additionally checks each referenced dependency.
    func validate(_ member: URL, directory: Bool = false) throws {
        guard url.isFileURL, member.isFileURL, url.path != "/",
              try FileManager.default.attributesOfItem(atPath: url.path)[.type] as? FileAttributeType == .typeDirectory
        else { throw ProjectError.invalidFolder }
        let prefix = url.pathComponents
        let parts = member.pathComponents
        guard parts.starts(with: prefix), directory || (parts.count > prefix.count && member.isManuscript)
        else { throw ProjectError.invalidMember }
        var current = url
        for (index, component) in parts.enumerated().dropFirst(prefix.count) {
            guard ![".", "..", ""].contains(component), !component.contains("/"),
                  !component.contains("\\"), !component.contains(":"), !component.utf8.contains(0)
            else { throw ProjectError.invalidMember }
            current = current.appending(component: component)
            let attributes = try FileManager.default.attributesOfItem(atPath: current.path)
            if !directory && index == parts.count - 1 {
                guard attributes[.type] as? FileAttributeType == .typeRegular else { throw ProjectError.invalidMember }
                guard let size = attributes[.size] as? Int, size <= SourceVersion.limit else {
                    throw ProjectError.invalidSource
                }
            } else if attributes[.type] as? FileAttributeType != .typeDirectory {
                throw ProjectError.invalidMember
            }
        }
    }

    struct Entry: Identifiable, Sendable {
        let id: URL
        let directory: Bool
    }

    func entries(in folder: URL) throws -> [Entry] {
        try validate(folder, directory: true)
        let keys: Set<URLResourceKey> = [.isRegularFileKey, .isDirectoryKey, .isSymbolicLinkKey, .isPackageKey]
        let children = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: Array(keys),
                                                                 options: .skipsHiddenFiles)
        return try children.compactMap { child -> Entry? in
            let info = try child.resourceValues(forKeys: keys)
            guard info.isSymbolicLink != true, info.isPackage != true else { return nil }
            if info.isDirectory == true { return Entry(id: child, directory: true) }
            if info.isRegularFile == true && child.isManuscript { return Entry(id: child, directory: false) }
            return nil
        }.sorted { $0.id.lastPathComponent.localizedStandardCompare($1.id.lastPathComponent) == .orderedAscending }
    }
}

// Both UIDocument's main-thread load and its background safe-write callback
// use this state. The stored base advances only after a successful write.
final class SourceVersion: @unchecked Sendable {
    static let limit = 16 << 20
    private let lock = NSLock()
    private var saved: Data?
    private var project: ProjectFolder?

    func setProject(_ folder: ProjectFolder?) {
        lock.withLock { project = folder }
    }

    func load(_ data: Data, dirty: Bool) throws -> String {
        guard data.count <= Self.limit, let text = String(data: data, encoding: .utf8) else {
            throw ProjectError.invalidSource
        }
        try lock.withLock {
            guard !dirty else { throw ProjectError.changed }
            saved = data
        }
        return text
    }

    func write(_ next: Data, to url: URL, creating: Bool, writer: () throws -> Void) throws {
        guard next.count <= Self.limit else { throw ProjectError.invalidSource }
        try lock.withLock {
            if creating {
                guard !FileManager.default.fileExists(atPath: url.path) else { throw ProjectError.changed }
            } else {
                try project?.validate(url)
                guard let saved,
                      let attributes = try? FileManager.default.attributesOfItem(atPath: url.path),
                      attributes[.type] as? FileAttributeType == .typeRegular,
                      attributes[.size] as? Int == saved.count else { throw ProjectError.changed }
                let handle = try FileHandle(forReadingFrom: url)
                defer { try? handle.close() }
                let current = try handle.read(upToCount: saved.count + 1) ?? Data()
                guard current == saved else { throw ProjectError.changed }
            }
            try writer()
            saved = next
        }
    }
}

// Checkpoints live outside Files and never travel in a project archive. A
// separate directory per open tab prevents two scenes replacing one another.
actor DraftStore {
    static let shared = DraftStore(root: URL.applicationSupportDirectory.appending(component: "Notum Drafts"))
    private let root: URL
    private var active = Set<UUID>()

    init(root: URL) { self.root = root }

    func save(id: UUID, filename: String, source: String) throws {
        try Task.checkCancellation()
        guard source.utf8.count <= SourceVersion.limit else { throw ProjectError.invalidSource }
        let folder = root.appending(component: id.uuidString, directoryHint: .isDirectory)
        let file = folder.appending(component: filename)
        guard file.isManuscript, file.lastPathComponent == filename else { throw ProjectError.invalidSource }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var privateFolder = root
        var flags = URLResourceValues()
        flags.isExcludedFromBackup = true
        try privateFolder.setResourceValues(flags)
        try Data(source.utf8).write(to: file, options: .atomic)
        active.insert(id)
    }

    func clear(id: UUID) throws {
        guard active.contains(id) else { return }
        try FileManager.default.removeItem(at: root.appending(component: id.uuidString))
        active.remove(id)
    }

    func available() throws -> [URL] {
        let manager = FileManager.default
        guard manager.fileExists(atPath: root.path) else { return [] }
        var result: [URL] = []
        for folder in try manager.contentsOfDirectory(at: root, includingPropertiesForKeys: nil) {
            guard let id = UUID(uuidString: folder.lastPathComponent), !active.contains(id) else { continue }
            for file in try manager.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
                where file.isManuscript {
                result.append(file)
            }
        }
        return result.sorted { $0.path < $1.path }
    }

    // A draft may come from a changed, moved or revoked Files grant. Recover
    // the text into a new folder instead of writing to the original location.
    func recover(_ draft: URL, into documents: URL = .documentsDirectory) throws -> URL {
        guard try available().contains(draft) else { throw ProjectError.invalidMember }
        let folder = draft.deletingLastPathComponent()
        let destination = documents.appending(component: "Recovered " + folder.lastPathComponent.prefix(8))
        try FileManager.default.moveItem(at: folder, to: destination)
        return destination.appending(component: draft.lastPathComponent)
    }
}
